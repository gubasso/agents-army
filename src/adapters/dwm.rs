//! The shipped desktop profile `dwm`.

use super::desktop::{Desktops, Move, Placed, Shown};
use super::ewmh::Display;

pub fn desktops() -> Result<Desktops, String> {
    let display = Display::connect()?;
    let desktops = display.desktops()?;
    // Without it, each window looks like one on every desktop.
    display.must_tell_the_desktops_of_windows()?;
    let windows = display.windows()?.into_iter();
    let windows = windows.map(|(window, desktop)| Placed {
        window: window.to_string(),
        desktop: desktop.and_then(|number| desktops.get(number).cloned()),
    });
    Ok(Desktops {
        windows: windows.collect(),
        desktops,
    })
}

pub fn place(input: &Move) -> Result<(), String> {
    let display = Display::connect()?;
    let desktops = display.desktops()?;
    let desktop = desktops.iter().position(|name| *name == input.desktop);
    let desktop = desktop.ok_or_else(|| {
        let all = desktops.join(", ");
        format!(
            "no desktop has the name `{}`. The desktops: {all}",
            input.desktop
        )
    })?;
    display.place(id(&input.window)?, desktop)
}

pub fn focus(input: &Shown) -> Result<(), String> {
    Display::connect()?.activate(id(&input.window)?)
}

fn id(window: &str) -> Result<u32, String> {
    let id = window.parse();
    id.map_err(|_| format!("`{window}` is no id of a window"))
}
