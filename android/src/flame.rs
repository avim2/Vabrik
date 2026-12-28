// The flame that says that the PC is in max mode (src\maxmode.rs), the same in the window and on the phone.
use eframe::egui::{self, pos2, Color32, Shape, Stroke};

/// the flame's own colour: amber says that something waits for the owner, red that something broke
pub const FLAME: Color32 = Color32::from_rgb(0xF0, 0x6A, 0x2A);
/// a flame, drawn: no font on every PC has one. `size` is its height
pub fn flame(p: &egui::Painter, c: egui::Pos2, size: f32, col: Color32) {
    let k = size / 24.0;
    let at = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k, c.y + (y - 12.0) * k);
    let curve = |v: &mut Vec<egui::Pos2>, a: [(f32, f32); 4]| {
        for i in 1..=8 {
            let (t, n) = (i as f32 / 8.0, a.map(|a| at(a.0, a.1)));
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            v.push(pos2((0..4).map(|j| n[j].x * w[j]).sum(), (0..4).map(|j| n[j].y * w[j]).sum()));
        }
    };
    let fill = |mid: (f32, f32), l: &[[(f32, f32); 4]], col: Color32| {
        let mut v = vec![];
        l.iter().for_each(|a| curve(&mut v, *a));
        // (seen from its middle every edge lies open, so triangles from there fill it)
        let mut m = egui::Mesh::default();
        m.colored_vertex(at(mid.0, mid.1), col);
        v.iter().for_each(|q| m.colored_vertex(*q, col));
        (0..v.len() as u32).for_each(|i| m.add_triangle(0, i + 1, (i + 1) % v.len() as u32 + 1));
        p.add(Shape::mesh(m));
        p.add(Shape::closed_line(v, Stroke::new(0.8, col)));
    };
    let body = [
        [(12.8, 1.8), (13.4, 5.6), (19.2, 8.8), (19.2, 14.8)],
        [(19.2, 14.8), (19.2, 19.0), (16.0, 22.2), (12.0, 22.2)],
        [(12.0, 22.2), (8.0, 22.2), (4.8, 19.0), (4.8, 14.8)],
        [(4.8, 14.8), (4.8, 11.8), (6.4, 9.6), (7.9, 8.0)],
        [(7.9, 8.0), (8.2, 9.6), (8.9, 10.8), (10.1, 11.3)],
        [(10.1, 11.3), (9.6, 7.6), (10.6, 4.2), (12.8, 1.8)],
    ];
    fill((12.0, 15.0), &body, col);
    // its brighter heart, where there is room for one
    if size >= 14.0 {
        let heart = [[(12.4, 12.6), (12.8, 14.4), (15.2, 15.4), (15.2, 18.0)], [(15.2, 18.0), (15.2, 20.0), (13.8, 21.0), (12.0, 21.0)], [(12.0, 21.0), (10.2, 21.0), (8.9, 20.0), (8.9, 18.0)], [(8.9, 18.0), (8.9, 15.8), (11.6, 15.0), (12.4, 12.6)]];
        fill((12.0, 18.0), &heart, Color32::from_rgb(0xFF, 0xC4, 0x5C));
    }
}
