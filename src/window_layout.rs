use gpui_kit::{Bounds, Pixels, Size, px, size};

/// Initial client bounds and resize minimum, in display logical pixels.
pub fn startup_geometry(work_area: Bounds<Pixels>) -> (Bounds<Pixels>, Size<Pixels>) {
    // GPUI fits the client rectangle; Windows expands it for the native frame.
    // Leave room on every edge instead of fitting the client flush to the work area.
    let available = work_area.size.map(|length| (length - px(64.)).max(px(1.)));
    let initial_size = size(px(1280.), px(840.)).min(&available);
    let minimum_size = size(px(920.), px(620.)).min(&initial_size);
    (
        Bounds::centered_at(work_area.center(), initial_size),
        minimum_size,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::point;

    fn assert_outer_frame_is_visible(work_area: Bounds<Pixels>) {
        let (client, minimum) = startup_geometry(work_area);
        // A representative Windows native frame extends beyond the GPUI client bounds.
        assert!(
            client.left() - px(8.) >= work_area.left(),
            "left frame is outside the desktop"
        );
        assert!(
            client.top() - px(24.) >= work_area.top(),
            "title bar is outside the desktop: {client:?}"
        );
        assert!(
            client.right() + px(8.) <= work_area.right(),
            "right frame is outside the desktop"
        );
        assert!(
            client.bottom() + px(24.) <= work_area.bottom(),
            "bottom frame overlaps the taskbar"
        );
        assert!(
            minimum.width <= client.size.width && minimum.height <= client.size.height,
            "native minimum forces the window larger than its fitted startup bounds"
        );
    }

    #[::core::prelude::v1::test]
    fn scaled_desktops_keep_the_titlebar_and_frame_visible() {
        for (width, height) in [(1920., 1040.), (1536., 824.), (1280., 688.), (960., 516.)] {
            assert_outer_frame_is_visible(Bounds::new(
                point(px(0.), px(0.)),
                size(px(width), px(height)),
            ));
        }
    }

    #[::core::prelude::v1::test]
    fn respects_work_area_offsets_on_secondary_displays() {
        assert_outer_frame_is_visible(Bounds::new(
            point(px(-1280.), px(-720.)),
            size(px(1280.), px(680.)),
        ));
        assert_outer_frame_is_visible(Bounds::new(
            point(px(40.), px(48.)),
            size(px(1200.), px(660.)),
        ));
    }

    #[::core::prelude::v1::test]
    fn resize_minimum_fits_a_small_work_area() {
        let work = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(450.)));
        let (client, minimum) = startup_geometry(work);
        assert!(minimum.width <= client.size.width && minimum.height <= client.size.height);
        assert_outer_frame_is_visible(work);
    }
}
