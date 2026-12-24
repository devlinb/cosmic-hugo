// SPDX-License-Identifier: GPL-3.0

use cosmic::iced::widget::scrollable;

/// Converts a vertical scroll position into an [`AbsoluteOffset`]
pub fn abs(y: f32) -> scrollable::AbsoluteOffset<Option<f32>> {
    scrollable::AbsoluteOffset {
        x: Some(0.0),
        y: Some(y),
    }
}
