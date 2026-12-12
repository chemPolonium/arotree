use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;

use arotree::app::{App, LayoutMode, ViewMode};
use arotree::arxml::{Model, load_paths};
use arotree::ui;

/// A TUI tree viewer for AUTOSAR ARXML files.
#[derive(Parser, Debug)]
#[command(name = "arotree", version, about, long_about = None)]
struct Args {
    /// ARXML files or directories to open. Directories are searched recursively.
    #[arg(value_name = "PATH", required = true, num_args = 1..)]
    paths: Vec<PathBuf>,

    /// Start in the raw XML tree instead of the logical ARXML view.
    #[arg(long)]
    xml: bool,

    /// Stack the tree and details panes vertically instead of side-by-side.
    #[arg(long)]
    vertical: bool,

    /// Percentage of the screen used by the tree pane (20-80).
    #[arg(long, default_value_t = 45, value_parser = clap::value_parser!(u16).range(20..=80))]
    tree_size: u16,

    /// Check references, print a report and exit (non-zero if any are broken).
    #[arg(long)]
    check: bool,
}

fn main() {
    match run() {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("arotree: {err:#}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<i32> {
    let args = Args::parse();
    let loaded = load_paths(&args.paths).context("load ARXML")?;

    for warning in &loaded.warnings {
        eprintln!("warning: {warning}");
    }

    if args.check {
        return Ok(check_report(&loaded.model));
    }

    let view = if args.xml {
        ViewMode::Xml
    } else {
        ViewMode::Logical
    };
    let layout = if args.vertical {
        LayoutMode::Vertical
    } else {
        LayoutMode::Horizontal
    };

    let mut app = App::new(loaded.model, loaded.warnings, view, layout, args.tree_size);
    ui::run(&mut app).context("run TUI")?;
    Ok(0)
}

fn check_report(model: &Model) -> i32 {
    let stats = model.stats;
    println!("arotree reference check");
    println!();
    println!("Files:      {}", format_num(stats.documents));
    println!("Elements:   {}", format_num(stats.nodes));
    println!(
        "References: {} ({} resolved, {} broken)",
        format_num(stats.references),
        format_num(stats.resolved),
        format_num(stats.broken)
    );

    let broken = model.broken_references();
    if broken.is_empty() {
        println!();
        println!("No broken references.");
        return 0;
    }

    println!();
    println!("Broken references:");
    for id in broken {
        let node = &model.nodes[id];
        let source = node.autosar_path.as_deref().unwrap_or(node.tag.as_str());
        println!("  x {}", node.ref_path.as_deref().unwrap_or("<no path>"));
        println!(
            "      from {} {}  ({})",
            node.tag,
            source,
            model.doc_title(id)
        );
    }
    1
}

fn format_num(value: usize) -> String {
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
