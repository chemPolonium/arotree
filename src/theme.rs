//! Small, dependency-free colour theme shared by the UI widgets.

use ratatui::style::{Color, Modifier, Style};

pub const BG: Color = Color::Rgb(16, 18, 24);
pub const PANEL: Color = Color::Rgb(22, 25, 33);
pub const POPUP_BG: Color = Color::Rgb(26, 30, 40);
pub const FG: Color = Color::Rgb(208, 212, 220);
pub const DIM: Color = Color::Rgb(112, 119, 132);
pub const FAINT: Color = Color::Rgb(74, 80, 92);
pub const ACCENT: Color = Color::Rgb(94, 184, 255);
pub const ACCENT_DIM: Color = Color::Rgb(52, 104, 148);
pub const GREEN: Color = Color::Rgb(126, 214, 146);
pub const RED: Color = Color::Rgb(242, 112, 122);
pub const YELLOW: Color = Color::Rgb(232, 194, 104);
pub const PURPLE: Color = Color::Rgb(194, 158, 242);
pub const CYAN: Color = Color::Rgb(100, 214, 214);
pub const ORANGE: Color = Color::Rgb(238, 158, 104);
pub const BORDER: Color = Color::Rgb(58, 64, 78);
pub const SELECT_BG: Color = Color::Rgb(40, 56, 84);
pub const MATCH_BG: Color = Color::Rgb(70, 62, 34);

pub fn base() -> Style {
    Style::default().fg(FG).bg(BG)
}

pub fn panel() -> Style {
    Style::default().fg(FG).bg(PANEL)
}

pub fn dim() -> Style {
    Style::default().fg(DIM)
}

pub fn faint() -> Style {
    Style::default().fg(FAINT)
}

pub fn accent() -> Style {
    Style::default().fg(ACCENT)
}

pub fn green() -> Style {
    Style::default().fg(GREEN)
}

pub fn red() -> Style {
    Style::default().fg(RED)
}

pub fn yellow() -> Style {
    Style::default().fg(YELLOW)
}

pub fn purple() -> Style {
    Style::default().fg(PURPLE)
}

pub fn cyan() -> Style {
    Style::default().fg(CYAN)
}

pub fn orange() -> Style {
    Style::default().fg(ORANGE)
}

pub fn selected() -> Style {
    Style::default().bg(SELECT_BG).add_modifier(Modifier::BOLD)
}

pub fn matched() -> Style {
    Style::default().bg(MATCH_BG)
}

pub fn border(focus: bool) -> Style {
    if focus {
        Style::default().fg(ACCENT)
    } else {
        Style::default().fg(BORDER)
    }
}

/// Colour tag names by their role in an ARXML model.
pub fn tag_style(tag: &str) -> Style {
    if tag == "AR-PACKAGE" {
        purple().add_modifier(Modifier::BOLD)
    } else if tag == "AUTOSAR" {
        accent().add_modifier(Modifier::BOLD)
    } else if tag.ends_with("-REF") || tag.ends_with("-TREF") || tag.ends_with("-IREF") {
        yellow()
    } else if tag.contains("INTERFACE") || tag.contains("COMPONENT") {
        cyan()
    } else if tag.contains("RUNNABLE") || tag.contains("BEHAVIOR") || tag.contains("EVENT") {
        orange()
    } else if tag == "SHORT-NAME" {
        accent()
    } else {
        Style::default().fg(Color::Rgb(160, 186, 214))
    }
}

pub fn reference_style(resolved: bool) -> Style {
    if resolved { green() } else { red() }
}
