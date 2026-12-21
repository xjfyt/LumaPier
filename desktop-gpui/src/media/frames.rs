use lumapier_media::{Frame, Ticket};

/// Calibrates B/G/R order, cropping, aspect ratio (circle), and motion (sweep).
/// No screen capture, network, system time or randomness.
pub(super) struct Chart {
    width: usize,
    height: usize,
    base: Vec<u8>,
}

impl Chart {
    pub fn new(display: usize) -> Self {
        let (width, height) = if display == 0 { (640, 360) } else { (360, 640) };
        let mut pixels = Vec::with_capacity(width * height * 4);
        let colors: [u32; 7] = [
            0xf0f5fa, 0xffd360, 0x15d2e4, 0x41d794, 0xc58aff, 0xf5626d, 0x306af5,
        ];
        for y in 0..height {
            let row = pixels.len();
            let background = if y % 40 == 0 { 0x245378 } else { 0x102c48 };
            let mut line = [0_u32; 640];
            line[..width].fill(background);
            for x in (0..width).step_by(40) {
                line[x] = 0x245378;
            }
            if (height / 12..height / 4).contains(&y) {
                for (i, color) in colors.iter().enumerate() {
                    line[i * width / 7..(i + 1) * width / 7].fill(*color);
                }
            }
            let dy = y.abs_diff(height * 3 / 5);
            if dy <= 80 {
                let dx = (6400 - dy * dy).isqrt();
                let center = width / 2;
                line[center - dx..=center + dx].fill(0x5bb7ff);
                if dy <= 75 {
                    let dx = (5625 - dy * dy).isqrt();
                    line[center - dx..=center + dx].fill(0x183958);
                }
            }
            if y < 2 || y >= height - 2 {
                line[..width].fill(0xffffff);
            }
            line[..2].fill(0xffffff);
            line[width - 2..width].fill(0xffffff);
            pixels.resize(row + width * 4, 0);
            for (pixel, rgb) in pixels[row..].as_chunks_mut::<4>().0.iter_mut().zip(&line) {
                pixel.copy_from_slice(&(rgb | 0xff000000).to_le_bytes());
            }
        }
        Self {
            width,
            height,
            base: pixels,
        }
    }

    pub fn draw(&self, ticket: Ticket) -> Frame {
        let mut pixels = self.base.clone();
        let sweep = 2 + (ticket.sequence % 120) as usize * (self.width - 9) / 119;
        for line in pixels
            .chunks_exact_mut(self.width * 4)
            .skip(2)
            .take(self.height - 4)
        {
            for pixel in line[sweep * 4..(sweep + 5) * 4].as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&[0xd3, 0xe4, 0x13, 0xff]);
            }
        }
        Frame {
            ticket,
            width: self.width as u32,
            height: self.height as u32,
            pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumapier_media::Inbox;
    #[test]
    fn chart_is_deterministic_bgra_and_changes_with_time_and_screen() {
        let queue = Inbox::new();
        let chart = Chart::new(0);
        let first = chart.draw(queue.ticket(0, 0));
        let second = Chart::new(1).draw(queue.ticket(1, 0));
        assert_eq!((first.width, first.height), (640, 360));
        assert_eq!((second.width, second.height), (360, 640));
        assert_eq!(first.pixels, chart.draw(queue.ticket(0, 120)).pixels);
        assert_ne!(first.pixels, chart.draw(queue.ticket(0, 60)).pixels);
        let offset = (640 * 40 + 100) * 4;
        assert_eq!(&first.pixels[offset..offset + 4], &[0x60, 0xd3, 0xff, 0xff]);
    }
}
