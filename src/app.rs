use std::collections::HashSet;

use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};

use crate::arxml::{Model, Node, NodeId, subtree_ref_stats};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Logical,
    Xml,
}

impl ViewMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Logical => "ARXML",
            Self::Xml => "XML",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Logical => Self::Xml,
            Self::Xml => Self::Logical,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    Horizontal,
    Vertical,
}

impl LayoutMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "side-by-side",
            Self::Vertical => "stacked",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneMode {
    Both,
    TreeOnly,
    SourceOnly,
}

impl PaneMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "both panes",
            Self::TreeOnly => "tree only",
            Self::SourceOnly => "source only",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Both => Self::TreeOnly,
            Self::TreeOnly => Self::SourceOnly,
            Self::SourceOnly => Self::Both,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Tree,
    Detail,
    Filter,
}

#[derive(Debug, Clone, Copy)]
pub enum StatusKind {
    Info,
    Ok,
    Error,
}

pub struct Status {
    pub text: String,
    pub kind: StatusKind,
}

pub struct Popup {
    pub title: &'static str,
    pub lines: Vec<Line<'static>>,
    pub scroll: usize,
    /// Height of the popup's inner area, updated by the renderer.  This lets
    /// key/mouse handling clamp the logical scroll to the real viewport.
    pub viewport_height: usize,
    pub prev_focus: Focus,
}

impl Popup {
    pub(crate) fn max_scroll(&self) -> usize {
        self.lines.len().saturating_sub(self.viewport_height.max(1))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct VisibleNode {
    pub id: NodeId,
    pub depth: usize,
    pub has_children: bool,
}

pub struct App {
    pub(crate) model: Model,
    pub(crate) warnings: Vec<String>,
    pub(crate) view: ViewMode,
    pub(crate) pane_mode: PaneMode,
    pub(crate) layout: LayoutMode,
    pub(crate) tree_percent: u16,
    pub(crate) selected: NodeId,
    pub(crate) offset: usize,
    pub(crate) visible: Vec<VisibleNode>,
    pub(crate) expanded_logical: HashSet<NodeId>,
    pub(crate) expanded_xml: HashSet<NodeId>,
    pub(crate) focus: Focus,
    pub(crate) filter_open: bool,
    pub(crate) filter_query: String,
    pub(crate) filter_cursor: usize,
    filter_snapshot: Option<(HashSet<NodeId>, HashSet<NodeId>)>,
    pub(crate) filter_matches: HashSet<NodeId>,
    filter_keep: HashSet<NodeId>,
    pub(crate) history: Vec<NodeId>,
    pub(crate) detail_scroll: usize,
    pub(crate) detail_hscroll: usize,
    pub(crate) detail_line_count: usize,
    pub(crate) detail_max_width: usize,
    pub(crate) tree_height: usize,
    pub(crate) popup: Option<Popup>,
    pub(crate) status: Option<Status>,
    pub(crate) should_quit: bool,
    pub(crate) tree_area: Rect,
    pub(crate) detail_area: Rect,
    pub(crate) filter_area: Rect,
    pub(crate) footer_area: Rect,
}

impl App {
    const MIN_TREE_PERCENT: u16 = 20;
    const MAX_TREE_PERCENT: u16 = 80;

    pub fn new(
        model: Model,
        warnings: Vec<String>,
        view: ViewMode,
        layout: LayoutMode,
        tree_percent: u16,
    ) -> Self {
        let mut expanded_logical = HashSet::new();
        let mut expanded_xml = HashSet::new();

        for (id, node) in model.nodes.iter().enumerate() {
            if node.is_package() {
                expanded_logical.insert(id);
            }
            if matches!(node.tag.as_str(), "AR-PACKAGES" | "AR-PACKAGE" | "ELEMENTS") {
                expanded_xml.insert(id);
            }
        }
        for &root in &model.roots {
            expanded_logical.insert(root);
            expanded_xml.insert(root);
        }

        let selected = model
            .nodes
            .iter()
            .position(Node::is_package)
            .or_else(|| model.roots.first().copied())
            .unwrap_or(0);

        let status = (!warnings.is_empty()).then(|| Status {
            text: format!(
                "Loaded with {} warning(s); press i for details",
                warnings.len()
            ),
            kind: StatusKind::Info,
        });

        let mut app = Self {
            model,
            warnings,
            view,
            pane_mode: PaneMode::Both,
            layout,
            tree_percent: tree_percent.clamp(Self::MIN_TREE_PERCENT, Self::MAX_TREE_PERCENT),
            selected,
            offset: 0,
            visible: Vec::new(),
            expanded_logical,
            expanded_xml,
            focus: Focus::Tree,
            filter_open: false,
            filter_query: String::new(),
            filter_cursor: 0,
            filter_snapshot: None,
            filter_matches: HashSet::new(),
            filter_keep: HashSet::new(),
            history: Vec::new(),
            detail_scroll: 0,
            detail_hscroll: 0,
            detail_line_count: 0,
            detail_max_width: 0,
            tree_height: 0,
            popup: None,
            status,
            should_quit: false,
            tree_area: Rect::default(),
            detail_area: Rect::default(),
            filter_area: Rect::default(),
            footer_area: Rect::default(),
        };
        app.recompute_visible();
        app.normalize_selection();
        app
    }

    pub fn on_event(&mut self, event: crossterm::event::Event) {
        match event {
            crossterm::event::Event::Key(key) => self.on_key(key),
            crossterm::event::Event::Mouse(mouse) => self.on_mouse(mouse),
            _ => {}
        }
    }

    fn on_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'C'))
        {
            self.should_quit = true;
            return;
        }

        if self.popup.is_some() {
            self.on_popup_key(key);
            return;
        }

        if self.focus == Focus::Filter {
            self.on_filter_key(key);
            return;
        }

        if key.code == KeyCode::Esc {
            if self.filter_open {
                self.close_filter(true);
            } else if self.focus == Focus::Detail {
                self.focus = Focus::Tree;
            } else {
                self.should_quit = true;
            }
            return;
        }

        self.status = None;

        // Actions that are available regardless of which pane has focus.
        match key.code {
            KeyCode::Char('q') => {
                self.should_quit = true;
                return;
            }
            KeyCode::Char('?') => {
                self.show_help();
                return;
            }
            KeyCode::Char('i') => {
                self.show_info();
                return;
            }
            KeyCode::Char('f' | '/') => {
                self.open_filter();
                return;
            }
            KeyCode::Char('v') => {
                self.toggle_view();
                return;
            }
            KeyCode::Tab => {
                self.focus = match self.pane_mode {
                    PaneMode::Both => match self.focus {
                        Focus::Tree => Focus::Detail,
                        Focus::Detail | Focus::Filter => Focus::Tree,
                    },
                    PaneMode::TreeOnly => Focus::Tree,
                    PaneMode::SourceOnly => Focus::Detail,
                };
                return;
            }
            KeyCode::Char('r') => {
                self.follow_reference();
                return;
            }
            KeyCode::Char('b') => {
                self.go_back();
                return;
            }
            KeyCode::Char('p') => {
                self.go_parent();
                return;
            }
            KeyCode::Char('m') => {
                self.cycle_pane_mode();
                return;
            }
            KeyCode::Char('s') => {
                self.toggle_layout();
                return;
            }
            KeyCode::Char('e') => {
                self.expand_all();
                return;
            }
            KeyCode::Char('c') => {
                self.collapse_all();
                return;
            }
            KeyCode::Char('+' | '=') => {
                self.adjust_tree_percent(2);
                return;
            }
            KeyCode::Char('-' | '_') => {
                self.adjust_tree_percent(-2);
                return;
            }
            _ => {}
        }

        if self.focus == Focus::Detail {
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => self.scroll_detail(-1, 0),
                KeyCode::Down | KeyCode::Char('j') => self.scroll_detail(1, 0),
                KeyCode::Left | KeyCode::Char('h') => self.scroll_detail(0, -2),
                KeyCode::Right | KeyCode::Char('l') => self.scroll_detail(0, 2),
                KeyCode::PageUp => self.scroll_detail(-10, 0),
                KeyCode::PageDown => self.scroll_detail(10, 0),
                KeyCode::Home | KeyCode::Char('g') => {
                    self.detail_scroll = 0;
                    self.detail_hscroll = 0;
                }
                KeyCode::End | KeyCode::Char('G') => {
                    self.detail_scroll = self.detail_line_count.saturating_sub(1);
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::PageUp => {
                let step = self.page_step();
                self.scroll_tree(-step);
            }
            KeyCode::PageDown => {
                let step = self.page_step();
                self.scroll_tree(step);
            }
            KeyCode::Home | KeyCode::Char('g') => self.select_first(),
            KeyCode::End | KeyCode::Char('G') => self.select_last(),
            KeyCode::Left | KeyCode::Char('h') => self.collapse_or_parent(),
            KeyCode::Right | KeyCode::Char('l') => self.expand_or_child(),
            KeyCode::Enter => {
                let node = &self.model.nodes[self.selected];
                if node.is_reference() {
                    self.follow_reference();
                } else {
                    self.toggle_expand();
                }
            }
            KeyCode::Char(' ') => self.toggle_expand(),
            _ => {}
        }
    }

    fn on_popup_key(&mut self, key: KeyEvent) {
        let close = matches!(
            key.code,
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?')
        );
        if close {
            let prev = self
                .popup
                .take()
                .map_or(Focus::Tree, |popup| popup.prev_focus);
            self.focus = prev;
            return;
        }

        let Some(popup) = self.popup.as_mut() else {
            return;
        };
        let max = popup.max_scroll();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                popup.scroll = popup.scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                popup.scroll = (popup.scroll + 1).min(max);
            }
            KeyCode::PageUp => {
                popup.scroll = popup.scroll.saturating_sub(10);
            }
            KeyCode::PageDown => {
                popup.scroll = (popup.scroll + 10).min(max);
            }
            KeyCode::Home | KeyCode::Char('g') => popup.scroll = 0,
            KeyCode::End | KeyCode::Char('G') => popup.scroll = max,
            _ => {}
        }
    }

    fn on_filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.close_filter(true),
            KeyCode::Enter | KeyCode::Tab => {
                if self.filter_query.trim().is_empty() {
                    self.close_filter(true);
                } else {
                    self.focus = Focus::Tree;
                }
            }
            KeyCode::Backspace => self.filter_backspace(),
            KeyCode::Delete => self.filter_delete(),
            KeyCode::Left => {
                self.filter_cursor = self.filter_cursor.saturating_sub(1);
            }
            KeyCode::Right => {
                self.filter_cursor = (self.filter_cursor + 1).min(self.filter_char_len());
            }
            KeyCode::Home => self.filter_cursor = 0,
            KeyCode::End => self.filter_cursor = self.filter_char_len(),
            KeyCode::Char('u' | 'U') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.filter_query.clear();
                self.filter_cursor = 0;
                self.apply_filter(false);
            }
            KeyCode::Char(c)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT) =>
            {
                self.filter_insert(c);
            }
            _ => {}
        }
    }

    fn filter_char_len(&self) -> usize {
        self.filter_query.chars().count()
    }

    fn filter_insert(&mut self, c: char) {
        let was_empty = self.filter_query.trim().is_empty();
        let mut chars: Vec<char> = self.filter_query.chars().collect();
        let index = self.filter_cursor.min(chars.len());
        chars.insert(index, c);
        self.filter_query = chars.into_iter().collect();
        self.filter_cursor = index + 1;
        self.apply_filter(was_empty);
    }

    fn filter_backspace(&mut self) {
        if self.filter_cursor == 0 {
            return;
        }
        let mut chars: Vec<char> = self.filter_query.chars().collect();
        let index = self.filter_cursor.min(chars.len());
        if index == 0 {
            return;
        }
        chars.remove(index - 1);
        self.filter_query = chars.into_iter().collect();
        self.filter_cursor = index - 1;
        self.apply_filter(false);
    }

    fn filter_delete(&mut self) {
        let mut chars: Vec<char> = self.filter_query.chars().collect();
        let index = self.filter_cursor.min(chars.len());
        if index >= chars.len() {
            return;
        }
        chars.remove(index);
        self.filter_query = chars.into_iter().collect();
        self.apply_filter(false);
    }

    fn open_filter(&mut self) {
        // The filter operates on the tree; make sure it is visible.
        if self.pane_mode == PaneMode::SourceOnly {
            self.pane_mode = PaneMode::Both;
        }
        if self.filter_snapshot.is_none() {
            self.filter_snapshot = Some((self.expanded_logical.clone(), self.expanded_xml.clone()));
        }
        self.filter_open = true;
        self.focus = Focus::Filter;
        self.filter_cursor = self.filter_char_len();
    }

    fn close_filter(&mut self, clear: bool) {
        if clear {
            self.filter_query.clear();
            self.filter_cursor = 0;
            self.filter_matches.clear();
            self.filter_keep.clear();
            if let Some((logical, xml)) = self.filter_snapshot.take() {
                self.expanded_logical = logical;
                self.expanded_xml = xml;
            }
        }
        self.filter_open = false;
        self.focus = Focus::Tree;
        self.recompute_visible();
        self.normalize_selection();
        self.ensure_selected_visible();
    }

    fn clear_filter(&mut self) {
        if self.filter_open || !self.filter_query.is_empty() {
            self.close_filter(true);
        }
    }

    fn apply_filter(&mut self, jump_to_match: bool) {
        if self.filter_query.trim().is_empty() {
            self.filter_matches.clear();
            self.filter_keep.clear();
            if let Some((logical, xml)) = self.filter_snapshot.take() {
                self.expanded_logical = logical;
                self.expanded_xml = xml;
            }
            self.recompute_visible();
            self.normalize_selection();
            self.ensure_selected_visible();
            return;
        }

        if self.filter_snapshot.is_none() {
            self.filter_snapshot = Some((self.expanded_logical.clone(), self.expanded_xml.clone()));
        }

        let query = self.filter_query.to_lowercase();
        let (matches, keep) = build_filter_sets(&self.model, &query);

        for &id in &matches {
            let mut current = Some(id);
            while let Some(node) = current {
                self.expanded_logical.insert(node);
                self.expanded_xml.insert(node);
                current = self.model.nodes[node].parent;
            }
        }

        self.filter_matches = matches;
        self.filter_keep = keep;
        self.recompute_visible();

        if jump_to_match
            || !self.visible.iter().any(|node| node.id == self.selected)
            || !self.filter_matches.contains(&self.selected)
        {
            let first = self
                .visible
                .iter()
                .find(|node| self.filter_matches.contains(&node.id))
                .or_else(|| self.visible.first())
                .map(|node| node.id);
            if let Some(first) = first {
                self.selected = first;
            }
        }

        self.detail_scroll = 0;
        self.detail_hscroll = 0;
        self.ensure_selected_visible();
    }

    fn recompute_visible(&mut self) {
        let mut visible = Vec::new();
        let expanded = match self.view {
            ViewMode::Logical => &self.expanded_logical,
            ViewMode::Xml => &self.expanded_xml,
        };
        let keep = self.filtering().then_some(&self.filter_keep);

        for &root in &self.model.roots {
            flatten_visible(
                &self.model,
                root,
                0,
                self.view,
                expanded,
                keep,
                &mut visible,
            );
        }
        self.visible = visible;
    }

    pub(crate) fn filtering(&self) -> bool {
        !self.filter_query.trim().is_empty()
    }

    fn selected_pos(&self) -> Option<usize> {
        self.visible
            .iter()
            .position(|node| node.id == self.selected)
    }

    pub(crate) fn ensure_selected_visible(&mut self) {
        if self.visible.is_empty() {
            self.offset = 0;
            return;
        }
        let pos = self.selected_pos().unwrap_or(0);
        let height = self.tree_height.max(1);
        if pos < self.offset {
            self.offset = pos;
        } else if pos >= self.offset + height {
            self.offset = pos + 1 - height;
        }
        let max_offset = self.visible.len().saturating_sub(height);
        if self.offset > max_offset {
            self.offset = max_offset;
        }
    }

    fn nearest_visible(&self, id: NodeId) -> Option<NodeId> {
        let mut current = Some(id);
        while let Some(node) = current {
            if self.visible.iter().any(|visible| visible.id == node) {
                return Some(node);
            }
            current = self.model.nodes[node].parent;
        }
        self.visible.first().map(|node| node.id)
    }

    fn normalize_selection(&mut self) {
        if self.visible.is_empty() {
            return;
        }
        if self.visible.iter().any(|node| node.id == self.selected) {
            return;
        }
        if self.filtering()
            && let Some(first) = self
                .visible
                .iter()
                .find(|node| self.filter_matches.contains(&node.id))
        {
            self.selected = first.id;
            return;
        }
        if let Some(nearest) = self.nearest_visible(self.selected) {
            self.selected = nearest;
        } else if let Some(first) = self.visible.first() {
            self.selected = first.id;
        }
    }

    fn init_selected_visible(&mut self) {
        self.recompute_visible();
        self.normalize_selection();
        self.ensure_selected_visible();
    }

    fn selected_visible(&self) -> Option<VisibleNode> {
        self.visible
            .iter()
            .find(|node| node.id == self.selected)
            .copied()
    }

    fn selected_expanded(&self) -> bool {
        match self.view {
            ViewMode::Logical => self.expanded_logical.contains(&self.selected),
            ViewMode::Xml => self.expanded_xml.contains(&self.selected),
        }
    }

    fn move_selection(&mut self, delta: isize) {
        if self.visible.is_empty() {
            return;
        }
        let current = self.selected_pos().unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, self.visible.len() as isize - 1) as usize;
        self.selected = self.visible[next].id;
        self.detail_scroll = 0;
        self.detail_hscroll = 0;
        self.ensure_selected_visible();
    }

    fn page_step(&self) -> isize {
        self.tree_height.saturating_sub(1).max(1) as isize
    }

    /// Scroll the tree viewport without changing the selected node.  This is
    /// used by the mouse wheel and PageUp/PageDown so that browsing a large
    /// ARXML tree does not constantly move the current selection.
    fn scroll_tree(&mut self, delta: isize) {
        if self.visible.is_empty() {
            self.offset = 0;
            return;
        }
        let height = self.tree_height.max(1);
        let max_offset = self.visible.len().saturating_sub(height);
        self.offset = self.offset.saturating_add_signed(delta).min(max_offset);
    }

    fn select_first(&mut self) {
        if let Some(first) = self.visible.first() {
            self.selected = first.id;
            self.offset = 0;
            self.detail_scroll = 0;
            self.detail_hscroll = 0;
        }
    }

    fn select_last(&mut self) {
        if let Some(last) = self.visible.last() {
            self.selected = last.id;
            self.detail_scroll = 0;
            self.detail_hscroll = 0;
            self.ensure_selected_visible();
        }
    }

    fn toggle_expand(&mut self) {
        let Some(visible) = self.selected_visible() else {
            return;
        };
        if !visible.has_children {
            return;
        }
        let expanded = match self.view {
            ViewMode::Logical => &mut self.expanded_logical,
            ViewMode::Xml => &mut self.expanded_xml,
        };
        if !expanded.remove(&self.selected) {
            expanded.insert(self.selected);
        }
        self.recompute_visible();
        self.normalize_selection();
        self.ensure_selected_visible();
    }

    fn expand_or_child(&mut self) {
        let Some(visible) = self.selected_visible() else {
            return;
        };
        if !visible.has_children {
            return;
        }
        if self.selected_expanded() {
            self.move_selection(1);
        } else {
            let expanded = match self.view {
                ViewMode::Logical => &mut self.expanded_logical,
                ViewMode::Xml => &mut self.expanded_xml,
            };
            expanded.insert(self.selected);
            self.recompute_visible();
            self.ensure_selected_visible();
        }
    }

    fn collapse_or_parent(&mut self) {
        let Some(visible) = self.selected_visible() else {
            return;
        };
        if visible.has_children && self.selected_expanded() {
            let expanded = match self.view {
                ViewMode::Logical => &mut self.expanded_logical,
                ViewMode::Xml => &mut self.expanded_xml,
            };
            expanded.remove(&self.selected);
            self.recompute_visible();
            self.normalize_selection();
            self.ensure_selected_visible();
        } else {
            self.go_parent();
        }
    }

    fn expand_all(&mut self) {
        let expanded = match self.view {
            ViewMode::Logical => &mut self.expanded_logical,
            ViewMode::Xml => &mut self.expanded_xml,
        };
        expanded.extend(0..self.model.nodes.len());
        self.recompute_visible();
        self.normalize_selection();
        self.ensure_selected_visible();
        self.set_status(StatusKind::Info, "Expanded all nodes");
    }

    fn collapse_all(&mut self) {
        let expanded = match self.view {
            ViewMode::Logical => &mut self.expanded_logical,
            ViewMode::Xml => &mut self.expanded_xml,
        };
        expanded.clear();
        self.recompute_visible();
        self.normalize_selection();
        self.ensure_selected_visible();
        self.set_status(StatusKind::Info, "Collapsed all nodes");
    }

    fn toggle_view(&mut self) {
        self.view = self.view.other();
        self.expand_ancestors(self.selected);
        self.init_selected_visible();
        self.detail_scroll = 0;
        self.detail_hscroll = 0;
        self.set_status(StatusKind::Info, format!("View: {}", self.view.label()));
    }

    fn toggle_layout(&mut self) {
        self.layout = self.layout.other();
        self.set_status(StatusKind::Info, format!("Layout: {}", self.layout.label()));
    }

    fn cycle_pane_mode(&mut self) {
        let next = self.pane_mode.next();
        // Hiding the tree while a tree filter is open would leave the filter
        // input visible but unusable; close it when entering source-only mode.
        if next == PaneMode::SourceOnly && self.filter_open {
            self.close_filter(true);
        }
        self.pane_mode = next;
        match self.pane_mode {
            PaneMode::Both => {}
            PaneMode::TreeOnly => self.focus = Focus::Tree,
            PaneMode::SourceOnly => self.focus = Focus::Detail,
        }
        self.set_status(
            StatusKind::Info,
            format!("Panes: {}", self.pane_mode.label()),
        );
    }

    fn adjust_tree_percent(&mut self, delta: i16) {
        let value = i32::from(self.tree_percent) + i32::from(delta);
        self.tree_percent = value.clamp(
            i32::from(Self::MIN_TREE_PERCENT),
            i32::from(Self::MAX_TREE_PERCENT),
        ) as u16;
        self.set_status(
            StatusKind::Info,
            format!("Tree pane: {}%", self.tree_percent),
        );
    }

    fn expand_ancestors(&mut self, id: NodeId) {
        let mut current = self.model.nodes[id].parent;
        while let Some(node) = current {
            self.expanded_logical.insert(node);
            self.expanded_xml.insert(node);
            current = self.model.nodes[node].parent;
        }
    }

    fn select_node(&mut self, id: NodeId, push_history: bool) {
        if id >= self.model.nodes.len() {
            return;
        }
        if push_history && id != self.selected {
            self.history.push(self.selected);
        }
        self.expand_ancestors(id);
        self.selected = id;
        self.recompute_visible();
        self.normalize_selection();
        self.detail_scroll = 0;
        self.detail_hscroll = 0;
        self.ensure_selected_visible();
    }

    fn follow_reference(&mut self) {
        let id = self.selected;
        let node = &self.model.nodes[id];
        let Some(ref_path) = node.ref_path.clone() else {
            self.set_status(StatusKind::Error, "Selected node is not a reference");
            return;
        };
        let targets = self.model.targets(id).to_vec();
        if targets.is_empty() {
            self.set_status(StatusKind::Error, format!("Broken reference: {ref_path}"));
            return;
        }

        self.clear_filter();
        let target = targets[0];
        let target_tag = self.model.nodes[target].tag.clone();
        let target_title = self.model.docs[self.model.nodes[target].doc].title.clone();
        let ambiguous = targets.len() > 1;
        self.select_node(target, true);
        let message = if ambiguous {
            format!(
                "Followed {ref_path} — {} candidates, showing first ({target_tag}, {target_title})",
                targets.len()
            )
        } else {
            format!("Followed {ref_path} → {target_tag} ({target_title})")
        };
        self.set_status(StatusKind::Ok, message);
    }

    fn go_back(&mut self) {
        if let Some(id) = self.history.pop() {
            self.select_node(id, false);
            self.set_status(StatusKind::Info, "Went back to previous location");
        } else {
            self.set_status(StatusKind::Info, "No previous location");
        }
    }

    fn go_parent(&mut self) {
        if let Some(parent) = self.model.nodes[self.selected].parent {
            self.select_node(parent, false);
        }
    }

    fn scroll_detail(&mut self, dy: isize, dx: isize) {
        self.detail_scroll = self
            .detail_scroll
            .saturating_add_signed(dy)
            .min(self.detail_line_count.saturating_sub(1));
        self.detail_hscroll = self
            .detail_hscroll
            .saturating_add_signed(dx)
            .min(self.detail_max_width.saturating_sub(1));
    }

    fn on_mouse(&mut self, mouse: MouseEvent) {
        if self.popup.is_some() {
            if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
                let prev = self
                    .popup
                    .take()
                    .map_or(Focus::Tree, |popup| popup.prev_focus);
                self.focus = prev;
            } else if let Some(popup) = self.popup.as_mut() {
                let max = popup.max_scroll();
                match mouse.kind {
                    MouseEventKind::ScrollUp => {
                        popup.scroll = popup.scroll.saturating_sub(3);
                    }
                    MouseEventKind::ScrollDown => {
                        popup.scroll = (popup.scroll + 3).min(max);
                    }
                    _ => {}
                }
            }
            return;
        }

        let position = Position::new(mouse.column, mouse.row);

        if self.filter_open && self.filter_area.contains(position) {
            self.focus = Focus::Filter;
            return;
        }

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if self.tree_area.contains(position) {
                    self.focus = Focus::Tree;
                    let top = self.tree_area.y.saturating_add(1);
                    let bottom = self.tree_area.bottom().saturating_sub(1);
                    if mouse.row >= top && mouse.row < bottom {
                        let row = usize::from(mouse.row - top);
                        let index = self.offset + row;
                        if let Some(node) = self.visible.get(index).copied() {
                            self.selected = node.id;
                            self.detail_scroll = 0;
                            self.detail_hscroll = 0;
                            self.status = None;

                            // Clicking the ▸/▾ affordance toggles expansion.
                            // The row layout is: indent (2 per depth), marker
                            // (glyph + space), then the node label.
                            let inner_x = self.tree_area.x.saturating_add(1);
                            let indent = u16::try_from(node.depth)
                                .unwrap_or(u16::MAX)
                                .saturating_mul(2);
                            let marker_x = inner_x.saturating_add(indent);
                            let on_marker = node.has_children
                                && mouse.column >= marker_x
                                && mouse.column < marker_x.saturating_add(2);
                            if on_marker {
                                self.toggle_expand();
                            }
                        }
                    }
                } else if self.detail_area.contains(position) {
                    self.focus = Focus::Detail;
                }
            }
            MouseEventKind::ScrollUp => {
                if self.tree_area.contains(position) {
                    self.scroll_tree(-3);
                } else if self.detail_area.contains(position) {
                    self.scroll_detail(-3, 0);
                }
            }
            MouseEventKind::ScrollDown => {
                if self.tree_area.contains(position) {
                    self.scroll_tree(3);
                } else if self.detail_area.contains(position) {
                    self.scroll_detail(3, 0);
                }
            }
            _ => {}
        }
    }

    fn set_status(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            kind,
        });
    }

    fn show_help(&mut self) {
        let prev_focus = self.focus;
        self.popup = Some(Popup {
            title: "Help",
            lines: help_lines(),
            scroll: 0,
            viewport_height: 1,
            prev_focus,
        });
    }

    fn show_info(&mut self) {
        let prev_focus = self.focus;
        self.popup = Some(Popup {
            title: "ARXML overview",
            lines: self.info_lines(),
            scroll: 0,
            viewport_height: 1,
            prev_focus,
        });
    }

    fn info_lines(&self) -> Vec<Line<'static>> {
        let stats = self.model.stats;
        let mut lines = Vec::new();
        lines.push(Line::from(Span::styled(
            "Model",
            theme::accent().add_modifier(Modifier::BOLD),
        )));
        lines.push(info_line("files", format_num(stats.documents), theme::FG));
        lines.push(info_line("elements", format_num(stats.nodes), theme::FG));
        lines.push(info_line("packages", format_num(stats.packages), theme::FG));
        lines.push(info_line(
            "references",
            format!(
                "{}  ({} resolved, {} broken)",
                format_num(stats.references),
                format_num(stats.resolved),
                if stats.broken == 0 {
                    "0".to_string()
                } else {
                    format_num(stats.broken)
                }
            ),
            if stats.broken == 0 {
                theme::GREEN
            } else {
                theme::RED
            },
        ));
        lines.push(Line::from(""));

        lines.push(Line::from(Span::styled(
            "Files",
            theme::accent().add_modifier(Modifier::BOLD),
        )));
        for doc in self.model.docs.iter().take(12) {
            let title = truncate(&doc.title, 40);
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(format!("{title:<40}"), theme::FG),
                Span::styled(
                    format!(
                        " {} elements  {} refs",
                        format_num(doc.node_count),
                        format_num(doc.reference_count)
                    ),
                    theme::dim(),
                ),
                if doc.broken_count > 0 {
                    Span::styled(
                        format!("  {} broken", format_num(doc.broken_count)),
                        theme::red(),
                    )
                } else {
                    Span::raw("")
                },
            ]));
        }
        if self.model.docs.len() > 12 {
            lines.push(Line::from(Span::styled(
                format!("  … {} more files", self.model.docs.len() - 12),
                theme::dim(),
            )));
        }
        lines.push(Line::from(""));

        let broken = self.model.broken_references();
        if broken.is_empty() {
            lines.push(Line::from(Span::styled(
                "✓ All references resolved",
                theme::green(),
            )));
        } else {
            lines.push(Line::from(vec![
                Span::styled(
                    "Broken references ",
                    theme::red().add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("({})", format_num(broken.len())), theme::dim()),
            ]));
            for id in broken.iter().take(20) {
                let node = &self.model.nodes[*id];
                let source = node
                    .autosar_path
                    .as_deref()
                    .unwrap_or(node.tag.as_str())
                    .to_string();
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled("✗ ", theme::red()),
                    Span::styled(
                        node.ref_path
                            .clone()
                            .unwrap_or_else(|| "<no path>".to_string()),
                        theme::red(),
                    ),
                ]));
                lines.push(Line::from(vec![
                    Span::raw("    "),
                    Span::styled(
                        format!(
                            "from {} {}  ({})",
                            node.tag,
                            source,
                            self.model.doc_title(*id)
                        ),
                        theme::dim(),
                    ),
                ]));
            }
            if broken.len() > 20 {
                lines.push(Line::from(Span::styled(
                    format!("  … {} more broken references", broken.len() - 20),
                    theme::dim(),
                )));
            }
        }

        if !self.warnings.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "Warnings",
                theme::yellow().add_modifier(Modifier::BOLD),
            )));
            for warning in self.warnings.iter().take(8) {
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(truncate(warning, 110), theme::yellow()),
                ]));
            }
            if self.warnings.len() > 8 {
                lines.push(Line::from(Span::styled(
                    format!("  … {} more warnings", self.warnings.len() - 8),
                    theme::dim(),
                )));
            }
        }

        lines
    }

    pub fn build_detail_text(&self) -> Text<'static> {
        let id = self.selected;
        if id >= self.model.nodes.len() {
            return Text::default();
        }
        let node = &self.model.nodes[id];
        let mut lines = Vec::new();

        let mut title = vec![Span::styled(
            format!("<{}>", node.tag),
            theme::tag_style(&node.tag).add_modifier(Modifier::BOLD),
        )];
        if let Some(short_name) = &node.short_name {
            title.push(Span::raw("  "));
            title.push(Span::styled(
                short_name.clone(),
                Style::default().fg(theme::FG).add_modifier(Modifier::BOLD),
            ));
        }
        lines.push(Line::from(title));
        lines.push(Line::from(""));

        if let Some(path) = &node.autosar_path {
            lines.push(meta_line("Path", path.clone(), theme::cyan()));
        }
        lines.push(meta_line(
            "File",
            self.model.docs[node.doc].path.display().to_string(),
            theme::dim(),
        ));
        if let Some(uuid) = node.uuid() {
            lines.push(meta_line("UUID", uuid.to_string(), theme::dim()));
        }
        if let Some(dest) = &node.dest {
            lines.push(meta_line("Type", dest.clone(), theme::purple()));
        }

        if let Some(ref_path) = &node.ref_path {
            if let Some(base) = node.attr("BASE") {
                lines.push(meta_line("Base", base.to_string(), theme::yellow()));
            }
            if let Some(raw) = &node.raw_ref
                && node.ref_path.as_deref() != Some(raw.as_str())
            {
                lines.push(meta_line("Raw ref", raw.clone(), theme::dim()));
            }
            let targets = self.model.targets(id);
            let resolved = !targets.is_empty();
            lines.push(meta_line(
                "Reference",
                ref_path.clone(),
                theme::reference_style(resolved),
            ));
            if let Some(&target) = targets.first() {
                let target_node = &self.model.nodes[target];
                lines.push(meta_line(
                    "Target",
                    format!(
                        "{}  {}",
                        target_node.tag,
                        target_node.autosar_path.as_deref().unwrap_or("?")
                    ),
                    theme::green(),
                ));
                lines.push(meta_line(
                    "Target file",
                    self.model.docs[target_node.doc].path.display().to_string(),
                    theme::dim(),
                ));
                if targets.len() > 1 {
                    lines.push(meta_line(
                        "Candidates",
                        format!("{} definitions, first shown", targets.len()),
                        theme::yellow(),
                    ));
                }
            } else {
                lines.push(meta_line(
                    "Status",
                    "BROKEN — no matching AUTOSAR path in loaded files".to_string(),
                    theme::red(),
                ));
            }
            lines.push(Line::from(Span::styled(
                "  press r or Enter to follow",
                theme::dim(),
            )));
        } else if !node.text.is_empty() {
            lines.push(meta_line(
                "Value",
                truncate(&node.text, 240),
                theme::green(),
            ));
        }

        let logical_children = self.model.logical_children(id).len();
        lines.push(meta_line(
            "Children",
            if logical_children == node.children.len() {
                format_num(node.children.len())
            } else {
                format!(
                    "{} raw / {} logical",
                    format_num(node.children.len()),
                    format_num(logical_children)
                )
            },
            Style::default().fg(theme::FG),
        ));

        let (refs, broken) = subtree_ref_stats(&self.model, id);
        if refs > 0 {
            lines.push(meta_line(
                "Subtree refs",
                if broken == 0 {
                    format!("{}  all resolved", format_num(refs))
                } else {
                    format!("{}  ({} broken)", format_num(refs), format_num(broken))
                },
                if broken == 0 {
                    Style::default().fg(theme::GREEN)
                } else {
                    Style::default().fg(theme::RED)
                },
            ));
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "XML source",
            theme::accent().add_modifier(Modifier::BOLD),
        )));

        let mut truncated = false;
        render_xml(&self.model, id, 0, &mut lines, &mut truncated);
        if truncated {
            lines.push(Line::from(Span::styled(
                "… subtree truncated",
                theme::yellow(),
            )));
        }

        Text::from(lines)
    }

    pub fn title(&self) -> &str {
        self.model.docs[self.model.nodes[self.selected].doc]
            .title
            .as_str()
    }

    pub fn selected_path(&self) -> String {
        let node = &self.model.nodes[self.selected];
        node.autosar_path
            .clone()
            .or_else(|| node.ref_path.clone())
            .unwrap_or_else(|| node.tag.clone())
    }
}

fn flatten_visible(
    model: &Model,
    id: NodeId,
    depth: usize,
    view: ViewMode,
    expanded: &HashSet<NodeId>,
    keep: Option<&HashSet<NodeId>>,
    out: &mut Vec<VisibleNode>,
) {
    if let Some(keep) = keep
        && !keep.contains(&id)
    {
        return;
    }

    let children: Vec<NodeId> = match view {
        ViewMode::Xml => model.nodes[id].children.clone(),
        ViewMode::Logical => model.logical_children(id),
    }
    .into_iter()
    .filter(|child| keep.is_none_or(|keep| keep.contains(child)))
    .collect();

    let has_children = !children.is_empty();
    out.push(VisibleNode {
        id,
        depth,
        has_children,
    });

    if has_children && expanded.contains(&id) {
        for child in children {
            flatten_visible(model, child, depth + 1, view, expanded, keep, out);
        }
    }
}

fn build_filter_sets(model: &Model, query: &str) -> (HashSet<NodeId>, HashSet<NodeId>) {
    let mut matches = HashSet::new();
    let mut keep = HashSet::new();
    for &root in &model.roots {
        filter_walk(model, root, query, &mut matches, &mut keep);
    }
    (matches, keep)
}

fn filter_walk(
    model: &Model,
    id: NodeId,
    query: &str,
    matches: &mut HashSet<NodeId>,
    keep: &mut HashSet<NodeId>,
) -> bool {
    let node = &model.nodes[id];
    let hit = node_matches(node, query);
    if hit {
        matches.insert(id);
    }

    let mut any = hit;
    for &child in &node.children {
        if filter_walk(model, child, query, matches, keep) {
            any = true;
        }
    }
    if any {
        keep.insert(id);
    }
    any
}

fn node_matches(node: &Node, query: &str) -> bool {
    let has = |value: &str| value.to_lowercase().contains(query);
    let path_hit = node.short_name.is_some() && node.autosar_path.as_deref().is_some_and(has);
    has(&node.tag)
        || node.short_name.as_deref().is_some_and(has)
        || path_hit
        || node.ref_path.as_deref().is_some_and(has)
        || node.raw_ref.as_deref().is_some_and(has)
        || node.dest.as_deref().is_some_and(has)
        || has(&node.text)
        || node
            .attrs
            .iter()
            .any(|(key, value)| key != "schemaLocation" && (has(key) || has(value)))
}

const MAX_DETAIL_LINES: usize = 4000;

fn render_xml(
    model: &Model,
    id: NodeId,
    indent: usize,
    lines: &mut Vec<Line<'static>>,
    truncated: &mut bool,
) {
    if lines.len() >= MAX_DETAIL_LINES {
        *truncated = true;
        return;
    }

    let node = &model.nodes[id];
    let pad = Span::styled("  ".repeat(indent), theme::faint());
    let mut spans = vec![pad, Span::styled("<", theme::faint())];
    spans.push(Span::styled(node.tag.clone(), theme::tag_style(&node.tag)));
    for (key, value) in &node.attrs {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(key.clone(), theme::yellow()));
        spans.push(Span::styled("=", theme::faint()));
        spans.push(Span::styled(format!("\"{value}\""), theme::green()));
    }

    let text = one_line(&node.text);
    let has_children = !node.children.is_empty();

    if !has_children {
        if text.is_empty() {
            spans.push(Span::styled("/>", theme::faint()));
            lines.push(Line::from(spans));
            return;
        }
        spans.push(Span::styled(">", theme::faint()));
        spans.push(Span::styled(
            text,
            if node.is_reference() {
                theme::reference_style(!model.targets(id).is_empty())
            } else {
                theme::green()
            },
        ));
        spans.push(Span::styled("</", theme::faint()));
        spans.push(Span::styled(node.tag.clone(), theme::tag_style(&node.tag)));
        spans.push(Span::styled(">", theme::faint()));
        lines.push(Line::from(spans));
        return;
    }

    spans.push(Span::styled(">", theme::faint()));
    if !text.is_empty() {
        spans.push(Span::styled(text, theme::green()));
    }
    lines.push(Line::from(spans));

    for &child in &node.children {
        if lines.len() >= MAX_DETAIL_LINES {
            *truncated = true;
            break;
        }
        render_xml(model, child, indent + 1, lines, truncated);
    }

    lines.push(Line::from(vec![
        Span::styled("  ".repeat(indent), theme::faint()),
        Span::styled("</", theme::faint()),
        Span::styled(node.tag.clone(), theme::tag_style(&node.tag)),
        Span::styled(">", theme::faint()),
    ]));
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

fn meta_line(label: &str, value: String, value_style: Style) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{label:<12} "), theme::dim()),
        Span::styled(value, value_style),
    ])
}

fn info_line(label: &str, value: String, value_color: ratatui::style::Color) -> Line<'static> {
    Line::from(vec![
        Span::raw("  "),
        Span::styled(format!("{label:<12} "), theme::dim()),
        Span::styled(value, Style::default().fg(value_color)),
    ])
}

pub(crate) fn format_num(value: usize) -> String {
    let raw = value.to_string();
    let mut out = String::with_capacity(raw.len() + raw.len() / 3);
    for (index, ch) in raw.chars().enumerate() {
        if index > 0 && (raw.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub(crate) fn truncate(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn help_lines() -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        "arotree — ARXML tree viewer",
        theme::accent().add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "References are indexed across every loaded file.",
        theme::dim(),
    )));
    lines.push(Line::from(""));

    section(&mut lines, "Navigation");
    key(&mut lines, "↑ / k", "move up");
    key(&mut lines, "↓ / j", "move down");
    key(&mut lines, "← / h", "collapse, or go to parent");
    key(&mut lines, "→ / l", "expand, or enter first child");
    key(&mut lines, "Enter / Space", "toggle selected node");
    key(
        &mut lines,
        "PgUp / PgDn",
        "scroll viewport one page (selection stays)",
    );
    key(&mut lines, "g / Home", "first node");
    key(&mut lines, "G / End", "last node");
    key(&mut lines, "e / c", "expand all / collapse all");
    key(&mut lines, "p", "go to parent");

    lines.push(Line::from(""));
    section(&mut lines, "Mouse");
    key(
        &mut lines,
        "Click ▸ / ▾",
        "expand or collapse the clicked node",
    );
    key(&mut lines, "Click row", "select the clicked node");
    key(&mut lines, "Wheel", "scroll the viewport (selection stays)");

    lines.push(Line::from(""));
    section(&mut lines, "ARXML");
    key(&mut lines, "r", "follow reference of selected node");
    key(&mut lines, "b", "go back to previous location");
    key(&mut lines, "v", "toggle ARXML / XML view");
    key(&mut lines, "i", "model overview and broken references");
    key(&mut lines, "f  or  /", "search names, paths, values, refs");
    key(&mut lines, "m", "cycle panes: both / tree / source");
    key(
        &mut lines,
        "Tab",
        "switch focus (when both panes are shown)",
    );
    key(&mut lines, "s", "toggle side-by-side / stacked layout");
    key(&mut lines, "+ / -", "resize tree pane");

    lines.push(Line::from(""));
    section(&mut lines, "Filter input");
    key(&mut lines, "Enter", "apply and return to the tree");
    key(&mut lines, "Esc", "clear the filter");
    key(&mut lines, "Ctrl+U", "clear the query");
    key(&mut lines, "← / →", "move cursor");
    key(&mut lines, "Ctrl+C", "quit");

    lines.push(Line::from(""));
    key(
        &mut lines,
        "q / Esc",
        "quit (closes popups and filters first)",
    );
    lines
}

fn section(lines: &mut Vec<Line<'static>>, title: &str) {
    lines.push(Line::from(Span::styled(
        title.to_string(),
        theme::accent().add_modifier(Modifier::BOLD),
    )));
}

fn key(lines: &mut Vec<Line<'static>>, keys: &str, description: &str) {
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(format!("{keys:<16}"), theme::yellow()),
        Span::styled(description.to_string(), Style::default().fg(theme::FG)),
    ]));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn demo_app() -> App {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/arxml/demo");
        let loaded = crate::arxml::load_paths(&[path]).unwrap();
        App::new(
            loaded.model,
            loaded.warnings,
            ViewMode::Logical,
            LayoutMode::Horizontal,
            45,
        )
    }

    #[test]
    fn scrolling_tree_does_not_move_selection() {
        let mut app = demo_app();
        app.tree_height = 10;
        app.expand_all();
        let selected = app.selected;
        let start = app.offset;

        app.scroll_tree(5);
        assert_eq!(app.selected, selected);
        assert_eq!(app.offset, start + 5);

        app.scroll_tree(-5);
        assert_eq!(app.selected, selected);
        assert_eq!(app.offset, start);
    }

    #[test]
    fn mouse_wheel_scrolls_viewport_without_selection_change() {
        let mut app = demo_app();
        app.tree_height = 10;
        app.expand_all();
        app.tree_area = Rect::new(0, 0, 60, 12);
        let selected = app.selected;
        let start = app.offset;

        app.on_mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 2,
            row: 2,
            modifiers: KeyModifiers::NONE,
        });

        assert_eq!(app.selected, selected);
        assert!(app.offset > start);
    }

    #[test]
    fn pane_mode_cycles_and_moves_focus() {
        let mut app = demo_app();
        assert_eq!(app.pane_mode, PaneMode::Both);
        app.focus = Focus::Detail;

        app.cycle_pane_mode();
        assert_eq!(app.pane_mode, PaneMode::TreeOnly);
        assert_eq!(app.focus, Focus::Tree);

        app.cycle_pane_mode();
        assert_eq!(app.pane_mode, PaneMode::SourceOnly);
        assert_eq!(app.focus, Focus::Detail);

        app.cycle_pane_mode();
        assert_eq!(app.pane_mode, PaneMode::Both);
        assert_eq!(app.focus, Focus::Detail);

        app.pane_mode = PaneMode::TreeOnly;
        app.focus = Focus::Tree;
        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Tree);

        app.pane_mode = PaneMode::SourceOnly;
        app.focus = Focus::Detail;
        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Detail);
    }

    #[test]
    fn source_only_closes_open_filter() {
        let mut app = demo_app();
        app.open_filter();
        app.filter_query = "door".to_string();
        app.focus = Focus::Tree;
        app.pane_mode = PaneMode::TreeOnly;

        app.cycle_pane_mode();

        assert_eq!(app.pane_mode, PaneMode::SourceOnly);
        assert!(!app.filter_open);
        assert!(app.filter_query.is_empty());
        assert_eq!(app.focus, Focus::Detail);
    }

    #[test]
    fn info_popup_has_no_duplicate_close_hint() {
        let app = demo_app();
        let text = app
            .info_lines()
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains("Esc / q close"));
    }

    #[test]
    fn popup_scroll_does_not_overshoot_bottom() {
        let mut app = demo_app();
        app.show_info();
        if let Some(popup) = app.popup.as_mut() {
            popup.viewport_height = 5;
        }

        app.on_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        let popup = app.popup.as_ref().unwrap();
        let max = popup.lines.len().saturating_sub(5);
        assert_eq!(popup.scroll, max);

        app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        let popup = app.popup.as_ref().unwrap();
        assert_eq!(popup.scroll, max.saturating_sub(1));
    }

    #[test]
    fn clicking_expander_toggles_node() {
        let mut app = demo_app();
        app.tree_area = Rect::new(0, 0, 80, 40);
        app.tree_height = 38;
        app.recompute_visible();
        app.ensure_selected_visible();

        let selected = app.selected;
        let pos = app
            .visible
            .iter()
            .position(|node| node.id == selected)
            .unwrap();
        let node = app.visible[pos];
        assert!(node.has_children);
        assert!(app.expanded_logical.contains(&selected));

        let row = app.tree_area.y + 1 + (pos - app.offset) as u16;
        let column = app.tree_area.x + 1 + (node.depth as u16) * 2;
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        app.on_mouse(click);
        assert_eq!(app.selected, selected);
        assert!(!app.expanded_logical.contains(&selected));

        app.on_mouse(click);
        assert_eq!(app.selected, selected);
        assert!(app.expanded_logical.contains(&selected));
    }
}
