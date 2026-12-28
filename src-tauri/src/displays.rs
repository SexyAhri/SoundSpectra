use crate::settings::Bounds;
use tauri::{AppHandle, Monitor, PhysicalPosition, PhysicalSize};

pub struct Display {
    pub suffix: String,
    pub monitor: Monitor,
}

pub fn connected(app: &AppHandle) -> Result<Vec<Display>, String> {
    let primary = app
        .primary_monitor()
        .map_err(|error| error.to_string())?
        .ok_or("找不到主显示器")?;
    let mut others = app
        .available_monitors()
        .map_err(|error| error.to_string())?;
    others.retain(|monitor| monitor.position() != primary.position());
    others.sort_by_key(|monitor| (monitor.position().x, monitor.position().y));
    Ok(std::iter::once(Display {
        suffix: String::new(),
        monitor: primary,
    })
    .chain(
        others
            .into_iter()
            .enumerate()
            .map(|(index, monitor)| Display {
                suffix: format!(":{}", index + 1),
                monitor,
            }),
    )
    .collect())
}

pub fn geometry(
    origin: &PhysicalPosition<i32>,
    size: &PhysicalSize<u32>,
    bounds: &Bounds,
) -> (i32, i32, i32, i32) {
    (
        origin.x + (bounds.x * size.width as f64).round() as i32,
        origin.y + (bounds.y * size.height as f64).round() as i32,
        (bounds.width * size.width as f64).round().max(1.0) as i32,
        (bounds.height * size.height as f64).round().max(1.0) as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_composition_fits_each_display_including_a_portrait_display_on_the_left() {
        let bounds = Bounds {
            x: 0.1,
            y: 0.8,
            width: 0.8,
            height: 0.15,
        };
        assert_eq!(
            geometry(
                &PhysicalPosition::new(0, 0),
                &PhysicalSize::new(2560, 1440),
                &bounds
            ),
            (256, 1152, 2048, 216)
        );
        assert_eq!(
            geometry(
                &PhysicalPosition::new(-1080, -240),
                &PhysicalSize::new(1080, 1920),
                &bounds
            ),
            (-972, 1296, 864, 288)
        );
    }
}
