//! ARXML parsing, AUTOSAR path indexing and reference resolution.
//!
//! The viewer keeps a read-only arena of XML elements.  Unlike a generic XML
//! tree viewer, every identifiable element (an element with a direct
//! `SHORT-NAME` child) also gets its AUTOSAR absolute path, for example
//! `/Demo/Interfaces/DoorStatus/Locked`.  All reference-like elements are
//! resolved against an index built from *all* loaded documents, so references
//! that point to another ARXML file work just as well as local ones.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use roxmltree::{Document as XmlDocument, Node as XmlNode};
use walkdir::WalkDir;

pub type NodeId = usize;

/// A single XML element from an ARXML document.
#[derive(Debug, Clone)]
pub struct Node {
    /// Index into [`Model::docs`].
    pub doc: usize,
    /// Local tag name, e.g. `AR-PACKAGE` or `PROVIDED-INTERFACE-TREF`.
    pub tag: String,
    /// Attributes in document order.
    pub attrs: Vec<(String, String)>,
    /// Direct text content, trimmed. Empty for container elements.
    pub text: String,
    pub children: Vec<NodeId>,
    pub parent: Option<NodeId>,
    /// Direct `SHORT-NAME` child, if present.
    pub short_name: Option<String>,
    /// AUTOSAR absolute path, e.g. `/Demo/Door`.
    ///
    /// Only identifiable elements get a path of their own; other elements
    /// inherit their closest identifiable ancestor's path.
    pub autosar_path: Option<String>,
    /// For reference-like elements: the resolved (or raw) AUTOSAR path.
    pub ref_path: Option<String>,
    /// The original reference text, before `BASE`-relative resolution.
    pub raw_ref: Option<String>,
    /// The `DEST` attribute of a reference, if present.
    pub dest: Option<String>,
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn uuid(&self) -> Option<&str> {
        self.attr("UUID")
    }

    pub fn is_package(&self) -> bool {
        self.tag == "AR-PACKAGE"
    }

    pub fn is_reference(&self) -> bool {
        self.ref_path.is_some()
    }

    /// A collection wrapper that the logical ARXML view can flatten.
    ///
    /// Only a small whitelist of structural collection tags is flattened.  It
    /// is tempting to flatten every unnamed container, but property containers
    /// such as `PROVIDED-COM-SPECS` and `NONQUEUED-SENDER-COM-SPEC` are not
    /// interchangeable with their children: doing so makes every com-spec
    /// property appear directly under an SWC port.
    pub fn is_transparent(&self) -> bool {
        self.short_name.is_none()
            && self.text.is_empty()
            && !self.children.is_empty()
            && self.ref_path.is_none()
            && matches!(
                self.tag.as_str(),
                "AR-PACKAGES"
                    | "ELEMENTS"
                    | "PORTS"
                    | "INTERNAL-BEHAVIORS"
                    | "EVENTS"
                    | "RUNNABLES"
                    | "OPERATIONS"
                    | "ARGUMENTS"
                    | "DATA-WRITE-ACCESSS"
                    | "DATA-READ-ACCESSS"
                    | "SUB-CONTAINERS"
            )
    }
}

#[derive(Debug, Clone)]
pub struct DocumentInfo {
    pub path: PathBuf,
    /// Short title used by the UI (normally the file name).
    pub title: String,
    pub root: NodeId,
    pub node_count: usize,
    pub reference_count: usize,
    pub broken_count: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Stats {
    pub documents: usize,
    pub nodes: usize,
    pub packages: usize,
    pub references: usize,
    pub resolved: usize,
    pub broken: usize,
}

/// The complete loaded model.  Documents share one arena so references can
/// freely resolve across files.
pub struct Model {
    pub nodes: Vec<Node>,
    pub roots: Vec<NodeId>,
    pub docs: Vec<DocumentInfo>,
    /// AUTOSAR path -> nodes that define it.  Multiple definitions can exist
    /// when the same path is present in more than one file.
    pub index: HashMap<String, Vec<NodeId>>,
    /// Reference node -> resolved target nodes.  An empty vector means the
    /// reference is broken.
    pub references: HashMap<NodeId, Vec<NodeId>>,
    pub stats: Stats,
}

/// Result of loading one or more paths.
pub struct LoadResult {
    pub model: Model,
    /// Non-fatal problems (unreadable files, malformed XML, ...).
    pub warnings: Vec<String>,
}

impl Model {
    pub fn find_by_path(&self, path: &str) -> Option<NodeId> {
        self.index
            .get(path)
            .and_then(|nodes| nodes.first().copied())
    }

    pub fn targets(&self, id: NodeId) -> &[NodeId] {
        self.references
            .get(&id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn is_broken_reference(&self, id: NodeId) -> bool {
        self.nodes[id].is_reference() && self.targets(id).is_empty()
    }

    pub fn doc_title(&self, id: NodeId) -> &str {
        &self.docs[self.nodes[id].doc].title
    }

    pub fn doc_path(&self, id: NodeId) -> &Path {
        &self.docs[self.nodes[id].doc].path
    }

    /// Children of a node in the logical ARXML view.
    ///
    /// `SHORT-NAME` children are hidden because they are already shown in the
    /// parent's label, and unnamed containers are transparently flattened.
    pub fn logical_children(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        self.collect_logical_children(id, &mut out);
        out
    }

    fn collect_logical_children(&self, id: NodeId, out: &mut Vec<NodeId>) {
        for &child in &self.nodes[id].children {
            let node = &self.nodes[child];
            if node.tag == "SHORT-NAME" {
                continue;
            }
            if node.is_transparent() {
                self.collect_logical_children(child, out);
            } else {
                out.push(child);
            }
        }
    }

    pub fn has_logical_children(&self, id: NodeId) -> bool {
        let mut scratch = Vec::new();
        self.collect_logical_children(id, &mut scratch);
        !scratch.is_empty()
    }

    /// All reference nodes whose path could not be resolved, in document
    /// order.
    pub fn broken_references(&self) -> Vec<NodeId> {
        let mut refs: Vec<NodeId> = self
            .references
            .iter()
            .filter_map(|(&id, targets)| targets.is_empty().then_some(id))
            .collect();
        refs.sort_unstable();
        refs
    }
}

fn collect_refs<F: FnMut(NodeId)>(model: &Model, id: NodeId, f: &mut F) {
    if model.nodes[id].is_reference() {
        f(id);
    }
    for &child in &model.nodes[id].children {
        collect_refs(model, child, f);
    }
}

/// Count references in a subtree (used by the details pane).
pub fn subtree_ref_stats(model: &Model, id: NodeId) -> (usize, usize) {
    let mut refs = 0;
    let mut broken = 0;
    collect_refs(model, id, &mut |node| {
        refs += 1;
        if model.is_broken_reference(node) {
            broken += 1;
        }
    });
    (refs, broken)
}

/// Load ARXML files or directories.  Directories are searched recursively for
/// `*.arxml` files.
pub fn load_paths(paths: &[PathBuf]) -> Result<LoadResult> {
    let mut warnings = Vec::new();
    let files = collect_files(paths, &mut warnings)?;

    if files.is_empty() {
        bail!(
            "no ARXML files found in {}",
            paths
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    let mut nodes = Vec::new();
    let mut roots = Vec::new();
    let mut docs = Vec::new();

    for path in &files {
        let doc_index = docs.len();
        match load_one(path, doc_index, &mut nodes) {
            Ok(root) => {
                let title = display_title(path);
                docs.push(DocumentInfo {
                    path: path.clone(),
                    title,
                    root,
                    node_count: 0,
                    reference_count: 0,
                    broken_count: 0,
                });
                roots.push(root);
            }
            Err(err) => warnings.push(format!("{}: {err:#}", path.display())),
        }
    }

    if docs.is_empty() {
        bail!(
            "failed to parse any ARXML file:\n{}",
            warnings
                .iter()
                .map(|warning| format!("  - {warning}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    // Resolve references that use ARXML reference bases (`BASE="..."` with a
    // value such as `A1`) against the enclosing package's REFERENCE-BASES.
    resolve_reference_bases(&mut nodes);

    // Index every identifiable node by its AUTOSAR path.
    let mut index: HashMap<String, Vec<NodeId>> = HashMap::new();
    for (id, node) in nodes.iter().enumerate() {
        if node.short_name.is_some()
            && let Some(path) = &node.autosar_path
        {
            index.entry(path.clone()).or_default().push(id);
        }
    }

    // Resolve all references against the global index.
    let mut references = HashMap::new();
    let mut stats = Stats::default();
    for (id, node) in nodes.iter().enumerate() {
        if let Some(target_path) = &node.ref_path {
            let targets = index.get(target_path).cloned().unwrap_or_default();
            stats.references += 1;
            if targets.is_empty() {
                stats.broken += 1;
                docs[node.doc].broken_count += 1;
            } else {
                stats.resolved += 1;
            }
            docs[node.doc].reference_count += 1;
            references.insert(id, targets);
        }
    }

    for node in &nodes {
        docs[node.doc].node_count += 1;
        if node.is_package() {
            stats.packages += 1;
        }
    }

    stats.documents = docs.len();
    stats.nodes = nodes.len();

    Ok(LoadResult {
        model: Model {
            nodes,
            roots,
            docs,
            index,
            references,
            stats,
        },
        warnings,
    })
}

fn collect_files(paths: &[PathBuf], warnings: &mut Vec<String>) -> Result<Vec<PathBuf>> {
    let mut files = BTreeSet::new();

    for path in paths {
        if path.is_dir() {
            let mut found = false;
            for entry in WalkDir::new(path).follow_links(false) {
                match entry {
                    Ok(entry) => {
                        if entry.file_type().is_file() && is_arxml(entry.path()) {
                            files.insert(absolute(entry.path()));
                            found = true;
                        }
                    }
                    Err(err) => warnings.push(err.to_string()),
                }
            }
            if !found {
                warnings.push(format!(
                    "{}: directory contains no .arxml files",
                    path.display()
                ));
            }
        } else if path.is_file() {
            files.insert(absolute(path));
        } else {
            warnings.push(format!("{}: no such file or directory", path.display()));
        }
    }

    Ok(files.into_iter().collect())
}

fn is_arxml(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("arxml"))
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn display_title(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| path.display().to_string(), str::to_string)
}

fn load_one(path: &Path, doc_index: usize, nodes: &mut Vec<Node>) -> Result<NodeId> {
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let text = decode_xml(&bytes).with_context(|| format!("decode {}", path.display()))?;
    let doc = XmlDocument::parse(&text).with_context(|| format!("parse XML {}", path.display()))?;
    let root = doc.root_element();
    let root_id = convert(root, None, None, doc_index, nodes);
    Ok(root_id)
}

/// Convert one XML element and its descendants into the arena.
fn convert(
    xml: XmlNode<'_, '_>,
    parent: Option<NodeId>,
    parent_path: Option<&str>,
    doc: usize,
    nodes: &mut Vec<Node>,
) -> NodeId {
    let tag = xml.tag_name().name().to_string();
    let attrs: Vec<(String, String)> = xml
        .attributes()
        .map(|attr| (attr.name().to_string(), attr.value().to_string()))
        .collect();
    let text = direct_text(xml);
    let short_name = xml
        .children()
        .find(|child| child.is_element() && child.tag_name().name() == "SHORT-NAME")
        .and_then(|child| child.text())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string);

    let autosar_path = short_name
        .as_deref()
        .map(|name| join_path(parent_path, name))
        .or_else(|| parent_path.map(str::to_string));

    let is_ref = is_reference_tag(&tag) && !text.is_empty();
    let ref_path = is_ref.then(|| text.clone());
    let raw_ref = ref_path.clone();
    let dest = attrs
        .iter()
        .find(|(key, _)| key == "DEST")
        .map(|(_, value)| value.clone());

    let id = nodes.len();
    nodes.push(Node {
        doc,
        tag,
        attrs,
        text,
        children: Vec::new(),
        parent,
        short_name,
        autosar_path,
        ref_path,
        raw_ref,
        dest,
    });

    let child_parent_path = nodes[id].autosar_path.clone();
    let children: Vec<NodeId> = xml
        .children()
        .filter(XmlNode::is_element)
        .map(|child| convert(child, Some(id), child_parent_path.as_deref(), doc, nodes))
        .collect();
    nodes[id].children = children;
    id
}

fn direct_text(node: XmlNode<'_, '_>) -> String {
    let mut text = String::new();
    for child in node.children().filter(XmlNode::is_text) {
        if let Some(value) = child.text() {
            text.push_str(value);
        }
    }
    text.trim().to_string()
}

fn is_reference_tag(tag: &str) -> bool {
    tag.ends_with("-REF") || tag.ends_with("-TREF") || tag.ends_with("-IREF") || tag == "REF"
}

/// Resolve `BASE`-relative references.
///
/// AUTOSAR allows a reference such as
///
/// ```xml
/// <COMPU-METHOD-REF DEST="COMPU-METHOD" BASE="CompuMethods">A1</COMPU-METHOD-REF>
/// ```
///
/// where `A1` is relative to the `REFERENCE-BASE` labelled `CompuMethods` in an
/// enclosing `AR-PACKAGE`.  The reference base points at a package, so the
/// final path is `<package-ref>/<reference-text>`.
fn resolve_reference_bases(nodes: &mut [Node]) {
    for id in 0..nodes.len() {
        let Some(raw) = nodes[id].ref_path.clone() else {
            continue;
        };
        if raw.starts_with('/') || raw.is_empty() {
            continue;
        }
        let Some(base) = nodes[id].attr("BASE").map(str::to_string) else {
            continue;
        };
        let Some(package) = reference_base_package(nodes, id, &base) else {
            continue;
        };
        let resolved = format!(
            "{}/{}",
            package.trim_end_matches('/'),
            raw.trim_start_matches('/')
        );
        nodes[id].ref_path = Some(resolved);
    }
}

fn reference_base_package(nodes: &[Node], id: NodeId, base: &str) -> Option<String> {
    let mut current = nodes[id].parent;
    while let Some(node_id) = current {
        let node = &nodes[node_id];
        if node.is_package() {
            let reference_bases = node
                .children
                .iter()
                .copied()
                .find(|child| nodes[*child].tag == "REFERENCE-BASES");
            if let Some(reference_bases) = reference_bases {
                for reference_base in &nodes[reference_bases].children {
                    let label = direct_child_text(nodes, *reference_base, "SHORT-LABEL");
                    if label.as_deref() != Some(base) {
                        continue;
                    }
                    let package = direct_child_text(nodes, *reference_base, "PACKAGE-REF");
                    if let Some(package) = package.filter(|path| path.starts_with('/')) {
                        return Some(package);
                    }
                }
            }
        }
        current = node.parent;
    }
    None
}

fn direct_child_text(nodes: &[Node], id: NodeId, tag: &str) -> Option<String> {
    nodes[id]
        .children
        .iter()
        .copied()
        .find(|child| nodes[*child].tag == tag)
        .map(|child| nodes[child].text.clone())
        .filter(|text| !text.is_empty())
}

fn join_path(parent: Option<&str>, name: &str) -> String {
    match parent {
        Some(parent) if !parent.is_empty() => format!("{parent}/{name}"),
        _ => format!("/{name}"),
    }
}

fn decode_xml(bytes: &[u8]) -> Result<String> {
    // UTF-8 BOM.
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(rest.to_vec()).context("invalid UTF-8");
    }

    // UTF-16 little/big endian, with BOM.
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, u16::from_be_bytes);
    }

    String::from_utf8(bytes.to_vec()).context("invalid UTF-8")
}

fn decode_utf16(bytes: &[u8], convert: fn([u8; 2]) -> u16) -> Result<String> {
    if !bytes.len().is_multiple_of(2) {
        bail!("truncated UTF-16 data");
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| convert(*chunk))
        .collect();
    String::from_utf16(&units).context("invalid UTF-16")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/arxml")
            .join(path)
    }

    #[test]
    fn autosar_paths_and_cross_file_references() {
        let result = load_paths(&[fixture("demo")]).unwrap();
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        let model = result.model;
        assert_eq!(model.docs.len(), 2);

        for path in [
            "/Demo",
            "/Demo/Interfaces",
            "/Demo/Interfaces/DoorStatus",
            "/Demo/Interfaces/DoorStatus/Locked",
            "/Demo/Components/Door",
            "/Demo/Components/Door/Status",
            "/Demo/Components/Door/DoorInternals/DoorMain",
            "/Demo/Types/boolean",
        ] {
            assert!(model.find_by_path(path).is_some(), "missing {path}");
        }

        let locked = model
            .find_by_path("/Demo/Interfaces/DoorStatus/Locked")
            .unwrap();
        assert_eq!(model.nodes[locked].tag, "VARIABLE-DATA-PROTOTYPE");

        let type_ref = model
            .nodes
            .iter()
            .enumerate()
            .find(|(_, node)| node.ref_path.as_deref() == Some("/Demo/Types/boolean"))
            .map(|(id, _)| id)
            .unwrap();
        let targets = model.targets(type_ref);
        assert_eq!(targets.len(), 1);
        assert_eq!(
            model.nodes[targets[0]].autosar_path.as_deref(),
            Some("/Demo/Types/boolean")
        );
        assert_eq!(
            model.docs[model.nodes[targets[0]].doc].title,
            "DemoTypes.arxml"
        );
    }

    #[test]
    fn dangling_reference_is_reported() {
        let result =
            load_paths(&[fixture("cantools/system-dangling-reference-4.2.arxml")]).unwrap();
        let model = result.model;
        assert_eq!(model.stats.references, 1);
        assert_eq!(model.stats.broken, 1);
        let broken = model.broken_references();
        assert_eq!(broken.len(), 1);
        assert_eq!(
            model.nodes[broken[0]].ref_path.as_deref(),
            Some("/PackageDoesNotExist/Message1")
        );
    }

    #[test]
    fn logical_view_flattens_wrappers_and_hides_short_names() {
        let result = load_paths(&[fixture("demo/Demo.arxml")]).unwrap();
        let model = result.model;
        let root = model.roots[0];
        let children = model.logical_children(root);
        assert!(
            children
                .iter()
                .any(|id| model.nodes[*id].tag == "AR-PACKAGE")
        );
        assert!(
            children
                .iter()
                .all(|id| model.nodes[*id].tag != "AR-PACKAGES")
        );

        let interfaces = model.find_by_path("/Demo/Interfaces").unwrap();
        let children = model.logical_children(interfaces);
        assert!(
            children
                .iter()
                .all(|id| model.nodes[*id].tag != "SHORT-NAME")
        );
        assert!(
            children
                .iter()
                .any(|id| model.nodes[*id].tag == "SENDER-RECEIVER-INTERFACE")
        );
    }

    #[test]
    fn resolves_base_relative_references() {
        let result = load_paths(&[fixture("bases")]).unwrap();
        let model = result.model;
        assert_eq!(model.stats.references, 4);
        assert_eq!(model.stats.broken, 0);

        let id = model
            .nodes
            .iter()
            .position(|node| {
                node.raw_ref.as_deref() == Some("A1") && node.attr("BASE") == Some("CompuMethods")
            })
            .unwrap();
        assert_eq!(
            model.nodes[id].ref_path.as_deref(),
            Some("/Bases/CompuMethods/A1")
        );
        assert_eq!(model.targets(id).len(), 1);

        let id = model
            .nodes
            .iter()
            .position(|node| {
                node.raw_ref.as_deref() == Some("MtrPerSecSqd")
                    && node.attr("BASE") == Some("Units")
            })
            .unwrap();
        assert_eq!(
            model.nodes[id].ref_path.as_deref(),
            Some("/Bases/Units/MtrPerSecSqd")
        );
        assert!(!model.targets(id).is_empty());
    }

    #[test]
    fn comspec_containers_keep_their_hierarchy() {
        let result = load_paths(&[fixture("comspec")]).unwrap();
        let model = result.model;
        let port = model.find_by_path("/ComSpecDemo/Sensor/Out").unwrap();

        let port_children = model.logical_children(port);
        assert!(
            port_children
                .iter()
                .any(|id| model.nodes[*id].tag == "PROVIDED-COM-SPECS")
        );
        assert!(
            !port_children
                .iter()
                .any(|id| model.nodes[*id].tag == "NONQUEUED-SENDER-COM-SPEC")
        );

        let provided = port_children
            .iter()
            .copied()
            .find(|id| model.nodes[*id].tag == "PROVIDED-COM-SPECS")
            .unwrap();
        let com_specs = model.logical_children(provided);
        assert_eq!(
            com_specs
                .iter()
                .filter(|id| model.nodes[**id].tag == "NONQUEUED-SENDER-COM-SPEC")
                .count(),
            2
        );
        assert!(
            !com_specs
                .iter()
                .any(|id| model.nodes[*id].tag == "DATA-ELEMENT-REF")
        );

        let com_spec = com_specs
            .iter()
            .copied()
            .find(|id| model.nodes[*id].tag == "NONQUEUED-SENDER-COM-SPEC")
            .unwrap();
        let properties = model.logical_children(com_spec);
        assert!(
            properties
                .iter()
                .any(|id| model.nodes[*id].tag == "DATA-ELEMENT-REF")
        );
        assert!(
            properties
                .iter()
                .any(|id| model.nodes[*id].tag == "INIT-VALUE")
        );
    }

    #[test]
    fn matlab_component_keeps_comspec_hierarchy() {
        let result = load_paths(&[fixture("matlab/EngineControl_component.arxml")]).unwrap();
        let model = result.model;
        let port = model
            .find_by_path("/Components/EngineControl/EngineStatus")
            .unwrap();

        let port_children = model.logical_children(port);
        assert!(
            port_children
                .iter()
                .any(|id| model.nodes[*id].tag == "PROVIDED-COM-SPECS")
        );
        assert!(
            !port_children
                .iter()
                .any(|id| model.nodes[*id].tag == "NONQUEUED-SENDER-COM-SPEC")
        );

        let provided = port_children
            .iter()
            .copied()
            .find(|id| model.nodes[*id].tag == "PROVIDED-COM-SPECS")
            .unwrap();
        let com_specs = model.logical_children(provided);
        assert!(
            com_specs
                .iter()
                .filter(|id| model.nodes[**id].tag == "NONQUEUED-SENDER-COM-SPEC")
                .count()
                >= 2
        );

        let com_spec = com_specs
            .iter()
            .copied()
            .find(|id| model.nodes[*id].tag == "NONQUEUED-SENDER-COM-SPEC")
            .unwrap();
        assert!(
            model
                .logical_children(com_spec)
                .iter()
                .any(|id| model.nodes[*id].tag == "DATA-ELEMENT-REF")
        );
    }

    #[test]
    fn handles_utf16_input() {
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-16\"?><AUTOSAR><AR-PACKAGES><AR-PACKAGE><SHORT-NAME>X</SHORT-NAME></AR-PACKAGE></AR-PACKAGES></AUTOSAR>";
        let mut bytes = vec![0xFF, 0xFE];
        for unit in xml.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let text = decode_xml(&bytes).unwrap();
        assert_eq!(text, xml);
    }
}
