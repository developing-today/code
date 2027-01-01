//! Ratatui presenter. Every cell carries two sampled framebuffer pixels.

use std::time::Duration;

use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};

use super::cartridges::Session;

fn draw(frame: &mut Frame<'_>, game: &Session) {
    let Rect { width, height, .. } = frame.area();
    if width < 2 || height < 6 {
        return;
    }
    let image = &game.frame;
    let heading = Paragraph::new(game.title.as_str()).wrap(Wrap { trim: true });
    frame.render_widget(heading, Rect::new(0, 0, width, 3));
    let status = Paragraph::new(game.status()).wrap(Wrap { trim: true });
    frame.render_widget(status, Rect::new(0, height - 2, width, 2));
    let columns = usize::from(width);
    let rows = usize::from(height - 5);
    let w = columns.min((rows * 2 * image.width / image.height).max(1));
    let h = rows.min((columns * image.height / (2 * image.width)).max(1));
    let buf = frame.buffer_mut();
    let color = |x: usize, y: usize| {
        let offset: usize = (y * image.width + x) * 4;
        let bytes = &image.pixels[offset..];
        Color::Rgb(bytes[0], bytes[1], bytes[2])
    };
    for row in 0..h {
        let top = 2 * row * image.height / (2 * h);
        let bottom = (2 * row + 1) * image.height / (2 * h);
        for column in 0..w {
            let x = column * image.width / w;
            let col = u16::try_from((columns - w) / 2 + column).unwrap_or_default();
            let line = u16::try_from(3 + (rows - h) / 2 + row).unwrap_or_default();
            buf[(col, line)]
                .set_char('▀')
                .set_fg(color(x, top))
                .set_bg(color(x, bottom));
        }
    }
}

fn run(terminal: &mut DefaultTerminal, game: &mut Session) -> Result<()> {
    loop {
        terminal.draw(|frame| draw(frame, game))?;
        let mut buttons = Vec::new();
        let mut control = None;
        if event::poll(Duration::from_millis(16))?
            && let Event::Key(key) = event::read()?
            && key.kind != KeyEventKind::Release
        {
            match key.code {
                KeyCode::Esc => break,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
                KeyCode::F(2) => control = Some("pause"),
                KeyCode::F(3) => control = Some("step"),
                KeyCode::F(5) => control = Some("save"),
                KeyCode::F(8) => control = Some("restore"),
                KeyCode::F(9) => control = Some("reset"),
                KeyCode::Left => buttons.push("ArrowLeft".into()),
                KeyCode::Right => buttons.push("ArrowRight".into()),
                KeyCode::Up => buttons.push("ArrowUp".into()),
                KeyCode::Down => buttons.push("ArrowDown".into()),
                KeyCode::Enter => buttons.push("Enter".into()),
                KeyCode::Backspace => buttons.push("Backspace".into()),
                KeyCode::Char(ch) if !ch.is_control() => buttons.push(ch.to_string()),
                _ => {}
            }
        }
        game.tick(&buttons, control)?;
    }
    Ok(())
}

pub fn present(mut game: Session) -> Result<()> {
    let mut terminal = ratatui::try_init()?;
    let result = run(&mut terminal, &mut game);
    ratatui::restore();
    result
}

#[test]
fn all_cartridges_draw_credited_terminal_frames() -> Result<()> {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    super::cartridges::exercise_all(|game| {
        let mut terminal = Terminal::new(TestBackend::new(160, 40))?;
        terminal.draw(|frame| draw(frame, &game))?;
        let buffer = terminal.backend().buffer();
        let row = |y: u16| {
            (0..160)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        };
        let header = (0..3).map(row).collect::<String>();
        assert!(header.contains("--cartridge-notices"));
        assert!(row(38).contains("Paused · Saved"));
        assert!((3..38).any(|y| {
            let cell = &buffer[(80, y)];
            cell.symbol() == "▀" && matches!(cell.fg, Color::Rgb(_, _, _))
        }));
        Ok(())
    })
}
