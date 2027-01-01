//! Малювання рідних вікон: фігури, значки й текст Onest на прозорому полотні.
//! Координати логічні, полотно саме множить їх на масштаб екрана.

use ab_glyph::{Font as _, FontRef, Glyph, PxScale, ScaleFont};
use std::f32::consts::TAU;
use std::sync::OnceLock;
use tiny_skia::*;

#[derive(Clone, Copy)]
pub struct Font {
    pub size: f32,
    pub bold: bool,
}

pub const TITLE: Font = Font {
    size: 13.0,
    bold: true,
};
pub const BODY: Font = Font {
    size: 13.0,
    bold: false,
};
pub const SMALL: Font = Font {
    size: 12.0,
    bold: false,
};
pub const BLOCK: Font = Font {
    size: 12.0,
    bold: true,
};

type Pair = [FontRef<'static>; 2];

/// Латиниця та кирилиця лежать в окремих файлах, як і у вікні.
fn faces(bold: bool) -> &'static Pair {
    static FACES: OnceLock<[Pair; 2]> = OnceLock::new();
    let all = FACES.get_or_init(|| {
        let face = |bytes| FontRef::try_from_slice(bytes).expect("bundled font");
        [
            [
                face(include_bytes!("../../fonts/onest-latin-400.ttf")),
                face(include_bytes!("../../fonts/onest-cyrillic-400.ttf")),
            ],
            [
                face(include_bytes!("../../fonts/onest-latin-600.ttf")),
                face(include_bytes!("../../fonts/onest-cyrillic-600.ttf")),
            ],
        ]
    });
    &all[usize::from(bold)]
}

/// Розставляє літери від нуля. Повертає їх зі шрифтом і загальну ширину у фізичних пікселях.
fn layout(text: &str, font: Font, scale: f32) -> (Vec<(&'static FontRef<'static>, Glyph)>, f32) {
    let pair = faces(font.bold);
    let mut x = 0.0;
    let mut last = None;
    let glyphs = text.chars().map(|c| {
        let face = pair
            .iter()
            .find(|f| f.glyph_id(c).0 != 0)
            .unwrap_or(&pair[0]);
        // Розмір у CSS - це кегль, а ab_glyph міряє висотою від верху до низу шрифту.
        let em = face.height_unscaled() / face.units_per_em().unwrap_or(1000.0);
        let px = PxScale::from(font.size * scale * em);
        let id = face.glyph_id(c);
        let scaled = face.as_scaled(px);
        if let Some((before, id_before)) = last
            && std::ptr::eq(before, face)
        {
            x += scaled.kern(id_before, id);
        }
        last = Some((face, id));
        let glyph = id.with_scale_and_position(px, ab_glyph::point(x, 0.0));
        x += scaled.h_advance(id);
        (face, glyph)
    });
    let glyphs = glyphs.collect();
    (glyphs, x)
}

/// Ширина рядка в логічних пікселях.
pub fn text_width(text: &str, font: Font) -> f32 {
    layout(text, font, 1.0).1
}

#[derive(Clone, Copy)]
pub enum Icon {
    Mouse,
    /// Половини одного значка: разом - пара навушників.
    LeftBud,
    RightBud,
    Keyboard,
    /// Значок самої програми: для трею.
    Hub,
}

pub struct Canvas {
    pub pixels: Pixmap,
    pub scale: f32,
}

impl Canvas {
    pub fn new(width: f32, height: f32, scale: f32) -> Self {
        let size = |v: f32| (v * scale).round().max(1.0) as u32;
        Self {
            pixels: Pixmap::new(size(width), size(height)).expect("size is above zero"),
            scale,
        }
    }

    fn paint(color: Color) -> Paint<'static> {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(color);
        paint
    }

    fn at(&self, x: f32, y: f32) -> Transform {
        Transform::from_translate(x, y).post_scale(self.scale, self.scale)
    }

    pub fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color) {
        let place = self.at(x, y);
        self.pixels.fill_path(
            &rounded(w, h, radius),
            &Self::paint(color),
            FillRule::Winding,
            place,
            None,
        );
    }

    /// Тонка межа, 1 px, усередині того самого округлого прямокутника.
    pub fn ring(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color) {
        let place = self.at(x, y);
        let mut path = PathBuilder::new();
        add_rounded(&mut path, (0.0, 0.0, w, h), radius);
        add_rounded(&mut path, (1.0, 1.0, w - 2.0, h - 2.0), radius - 1.0);
        let path = path.finish().expect("a rectangle");
        let paint = Self::paint(color);
        self.pixels
            .fill_path(&path, &paint, FillRule::EvenOdd, place, None);
    }

    /// Значок 20x20, лінії 1,5 (docs/DESIGN.md).
    pub fn icon(&mut self, icon: Icon, x: f32, y: f32, size: f32, color: Color) {
        let stroke = Stroke {
            width: 1.5,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let place = Transform::from_scale(size / 20.0, size / 20.0)
            .post_translate(x, y)
            .post_scale(self.scale, self.scale);
        self.pixels
            .stroke_path(&outline(icon), &Self::paint(color), &stroke, place, None);
    }

    /// Рядок, відцентрований по вертикалі у смузі `y..y + height`.
    pub fn text(&mut self, text: &str, x: f32, y: f32, height: f32, font: Font, color: Color) {
        let scale = self.scale;
        let (glyphs, _) = layout(text, font, scale);
        let face = &faces(font.bold)[0];
        let em = face.units_per_em().unwrap_or(1000.0);
        let (up, down) = (face.ascent_unscaled() / em, face.descent_unscaled() / em);
        let middle = (y + height / 2.0) * scale;
        // Лише цілі пікселі: інакше рядок розпливається.
        let base = (middle + (up + down) / 2.0 * font.size * scale).round();
        let left = (x * scale).round();
        for (face, mut glyph) in glyphs {
            glyph.position.x += left;
            glyph.position.y = base;
            let Some(shape) = face.outline_glyph(glyph) else {
                continue;
            };
            let corner = shape.px_bounds().min;
            shape.draw(|px, py, cover| {
                self.blend(
                    corner.x as i32 + px as i32,
                    corner.y as i32 + py as i32,
                    color,
                    cover,
                );
            });
        }
    }

    pub fn text_right(
        &mut self,
        text: &str,
        right: f32,
        y: f32,
        height: f32,
        font: Font,
        color: Color,
    ) {
        self.text(text, right - text_width(text, font), y, height, font, color);
    }

    fn blend(&mut self, x: i32, y: i32, color: Color, cover: f32) {
        let (w, h) = (self.pixels.width() as i32, self.pixels.height() as i32);
        if x < 0 || y < 0 || x >= w || y >= h {
            return;
        }
        let ink = color.premultiply();
        let ink =
            [ink.red(), ink.green(), ink.blue(), ink.alpha()].map(|v| v * cover.clamp(0.0, 1.0));
        let at = ((y * w + x) * 4) as usize;
        for (byte, new) in self.pixels.data_mut()[at..at + 4].iter_mut().zip(ink) {
            *byte = (new * 255.0 + f32::from(*byte) * (1.0 - ink[3]))
                .round()
                .min(255.0) as u8;
        }
    }

    /// Пікселі так, як їх чекає Windows: BGRA з уже врахованою прозорістю.
    pub fn bgra(&self) -> Vec<u8> {
        let mut bytes = self.pixels.data().to_vec();
        bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p.swap(0, 2));
        bytes
    }
}

/// Дуга кола. Кути в частках повного оберту за годинниковою стрілкою, 0 - праворуч.
fn arc(path: &mut PathBuilder, center: (f32, f32), radius: f32, from: f32, sweep: f32) {
    let steps = (sweep.abs() * 4.0).ceil().max(1.0) as usize;
    let step = sweep / steps as f32 * TAU;
    let reach = 4.0 / 3.0 * (step / 4.0).tan() * radius;
    for i in 0..steps {
        let (a, b) = (
            from * TAU + step * i as f32,
            from * TAU + step * (i + 1) as f32,
        );
        let on = |t: f32| (center.0 + radius * t.cos(), center.1 + radius * t.sin());
        let ((ax, ay), (bx, by)) = (on(a), on(b));
        path.cubic_to(
            ax - reach * a.sin(),
            ay + reach * a.cos(),
            bx + reach * b.sin(),
            by - reach * b.cos(),
            bx,
            by,
        );
    }
}

fn add_rounded(path: &mut PathBuilder, (x, y, w, h): (f32, f32, f32, f32), radius: f32) {
    let r = radius.min(w / 2.0).min(h / 2.0);
    path.move_to(x + r, y);
    path.line_to(x + w - r, y);
    arc(path, (x + w - r, y + r), r, 0.75, 0.25);
    path.line_to(x + w, y + h - r);
    arc(path, (x + w - r, y + h - r), r, 0.0, 0.25);
    path.line_to(x + r, y + h);
    arc(path, (x + r, y + h - r), r, 0.25, 0.25);
    path.line_to(x, y + r);
    arc(path, (x + r, y + r), r, 0.5, 0.25);
    path.close();
}

fn rounded(w: f32, h: f32, radius: f32) -> Path {
    let mut path = PathBuilder::new();
    add_rounded(&mut path, (0.0, 0.0, w, h), radius);
    path.finish().expect("a rectangle")
}

/// Ті самі контури, що й у `ui/src/components/Icon.tsx`.
fn outline(icon: Icon) -> Path {
    let mut p = PathBuilder::new();
    match icon {
        Icon::Mouse => {
            add_rounded(&mut p, (5.5, 2.5, 9.0, 15.0), 4.5);
            p.move_to(10.0, 5.5);
            p.line_to(10.0, 8.5);
        }
        Icon::LeftBud | Icon::RightBud => {
            // Правий навушник - віддзеркалений лівий.
            let left = matches!(icon, Icon::LeftBud);
            let x = |v: f32| if left { v } else { 20.0 - v };
            let turn = |from: f32, sweep: f32| {
                if left {
                    (from, sweep)
                } else {
                    (0.5 - from, -sweep)
                }
            };
            p.move_to(x(8.5), 9.5);
            p.line_to(x(8.5), 6.0);
            let (from, sweep) = turn(0.0, -0.75);
            arc(&mut p, (x(5.5), 6.0), 3.0, from, sweep);
            p.line_to(x(6.0), 9.0);
            p.line_to(x(6.0), 15.2);
            let (from, sweep) = turn(0.5, -0.5);
            arc(&mut p, (x(7.25), 15.2), 1.25, from, sweep);
            p.line_to(x(8.5), 9.5);
        }
        Icon::Keyboard => {
            add_rounded(&mut p, (1.8, 5.0, 16.4, 10.0), 1.8);
            // Крапки - найкоротші лінії з круглими кінцями.
            for (x, y, length) in [
                (5.0, 8.0, 0.01),
                (8.3, 8.0, 0.01),
                (11.6, 8.0, 0.01),
                (15.0, 8.0, 0.01),
                (6.0, 12.0, 8.0),
            ] {
                p.move_to(x, y);
                p.line_to(x + length, y);
            }
        }
        Icon::Hub => {
            for (x, y) in [(3.0, 3.0), (11.0, 3.0), (3.0, 11.0), (11.0, 11.0)] {
                add_rounded(&mut p, (x, y, 6.0, 6.0), 1.0);
            }
        }
    }
    p.finish().expect("an icon")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_of_the_translations_is_in_the_font() {
        for json in [
            include_str!("../../../locales/uk.json"),
            include_str!("../../../locales/en.json"),
        ] {
            for c in json.chars().filter(|c| !c.is_control()) {
                for bold in [false, true] {
                    assert!(faces(bold).iter().any(|f| f.glyph_id(c).0 != 0), "{c:?}");
                }
            }
        }
    }

    #[test]
    fn text_grows_with_scale_and_length() {
        let width = |t| text_width(t, BLOCK);
        assert!(width("100%") > width("64%"));
        let (_, double) = layout("64%", BLOCK, 2.0);
        assert!((double / width("64%") - 2.0).abs() < 0.01);
    }

    #[test]
    fn paints_inside_the_canvas_only() {
        let mut c = Canvas::new(10.0, 10.0, 1.5);
        c.text("Довгий рядок", -5.0, -5.0, 40.0, TITLE, Color::WHITE);
        assert_eq!((c.pixels.width(), c.bgra().len()), (15, 15 * 15 * 4));
    }
}
