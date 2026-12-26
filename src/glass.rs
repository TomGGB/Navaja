//! Cristal: el fondo de pantalla, muy desenfocado y teñido, detrás de cada isla.
//! Todo ocurre en local; la imagen solo se lee para sacar sus colores.
use crate::theme::pal;
use eframe::egui::{self, Color32, ColorImage, Rect, Shadow, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const W: usize = 48;
const H: usize = 27;

/// Fondo reducido a unas pocas muestras suaves.
pub struct Wall {
    px: Vec<[f32; 3]>,
    /// Tono y saturación dominantes, para el color de acento.
    pub accent: Option<(f32, f32)>,
}

impl Wall {
    /// Aurora propia para cuando no hay fondo de pantalla legible.
    pub fn fallback() -> Self {
        let blobs = [
            (0.1, 0.1, [84.0, 60.0, 200.0]),
            (0.45, 0.95, [28.0, 100.0, 214.0]),
            (0.75, 0.1, [196.0, 70.0, 130.0]),
            (1.0, 0.75, [240.0, 140.0, 90.0]),
        ];
        let px = (0..W * H)
            .map(|i| {
                let (x, y) = ((i % W) as f32 / W as f32, (i / W) as f32 / H as f32);
                let mut c = [22.0, 18.0, 40.0];
                for (bx, by, col) in blobs {
                    let k = (-((x - bx).powi(2) + (y - by).powi(2)) / 0.09).exp();
                    for n in 0..3 {
                        c[n] += (col[n] - c[n]) * k;
                    }
                }
                c
            })
            .collect();
        Wall { px, accent: None }
    }

    fn from_image(img: &image::DynamicImage) -> Self {
        let small = img.resize_exact(W as u32, H as u32, image::imageops::FilterType::Triangle).to_rgb8();
        let sharp: Vec<[f32; 3]> = small.pixels().map(|p| p.0.map(f32::from)).collect();
        let accent = dominant(&sharp);
        let mut px = blur(&blur(&sharp));
        if accent.is_none() {
            // Un fondo negro o gris dejaría un cristal sin vida: se le suma la aurora propia.
            for (p, a) in px.iter_mut().zip(Wall::fallback().px) {
                *p = std::array::from_fn(|n| p[n] * 0.4 + a[n] * 0.6);
            }
        }
        Wall { accent, px }
    }

    fn sample(&self, x: f32, y: f32) -> [f32; 3] {
        let (fx, fy) = (x * (W - 1) as f32, y * (H - 1) as f32);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(W - 1), (y0 + 1).min(H - 1));
        // Curva suave entre muestras para que no se noten los cuadros.
        let s = |t: f32| t * t * (3.0 - 2.0 * t);
        let (tx, ty) = (s(fx.fract()), s(fy.fract()));
        std::array::from_fn(|n| {
            let p = |x: usize, y: usize| self.px[y * W + x][n];
            let top = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * tx;
            let bottom = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * tx;
            top + (bottom - top) * ty
        })
    }

    /// Imagen teñida: el texto debe leerse sobre cualquier fondo.
    pub fn render(&self, dark: bool) -> ColorImage {
        const TW: usize = 640;
        const TH: usize = 360;
        let (tint, mix) = if dark { ([17.0, 15.0, 24.0], 0.74) } else { ([252.0, 250.0, 255.0], 0.83) };
        let mut rgb = Vec::with_capacity(TW * TH * 3);
        for y in 0..TH {
            for x in 0..TW {
                let c = self.sample(x as f32 / (TW - 1) as f32, y as f32 / (TH - 1) as f32);
                let grey = (c[0] + c[1] + c[2]) / 3.0;
                // Un poco de ruido evita las franjas en los degradados oscuros.
                let n = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
                let n = ((n ^ (n >> 13)).wrapping_mul(1_274_126_177) >> 24) as f32 / 255.0 - 0.5;
                for k in 0..3 {
                    let vivid = (grey + (c[k] - grey) * 1.35).clamp(0.0, 255.0);
                    rgb.push((vivid + (tint[k] - vivid) * mix + n * 1.6).round().clamp(0.0, 255.0) as u8);
                }
            }
        }
        ColorImage::from_rgb([TW, TH], &rgb)
    }
}

fn blur(src: &[[f32; 3]]) -> Vec<[f32; 3]> {
    const R: i32 = 5;
    let pass = |src: &[[f32; 3]], dx: i32, dy: i32| -> Vec<[f32; 3]> {
        (0..W * H)
            .map(|i| {
                let (x, y) = ((i % W) as i32, (i / W) as i32);
                let mut sum = [0.0; 3];
                let mut total = 0.0;
                for k in -R..=R {
                    let w = (-(k * k) as f32 / 12.0).exp();
                    let sx = (x + k * dx).clamp(0, W as i32 - 1) as usize;
                    let sy = (y + k * dy).clamp(0, H as i32 - 1) as usize;
                    for n in 0..3 {
                        sum[n] += src[sy * W + sx][n] * w;
                    }
                    total += w;
                }
                sum.map(|v| v / total)
            })
            .collect()
    };
    pass(&pass(src, 1, 0), 0, 1)
}

/// Tono con más presencia entre los colores vivos. `None` si el fondo es gris.
fn dominant(px: &[[f32; 3]]) -> Option<(f32, f32)> {
    let mut bins = [(0.0f32, 0.0f32, 0.0f32); 24];
    for p in px {
        let (h, s, v) = hsv(*p);
        let w = s * s * v;
        let b = &mut bins[((h * 24.0) as usize).min(23)];
        *b = (b.0 + w, b.1 + h * w, b.2 + s * w);
    }
    let best = bins.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    (best.0 > px.len() as f32 * 0.012).then_some((best.1 / best.0, best.2 / best.0))
}

fn hsv([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let c = egui::ecolor::Hsva::from_srgb([r as u8, g as u8, b as u8]);
    (c.h, c.s, c.v)
}

/// Ruta del fondo actual y su fecha, para no volver a leerlo si no cambió.
pub type Key = (PathBuf, Option<SystemTime>);

#[cfg(windows)]
fn wallpaper() -> Option<PathBuf> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};
    let mut buf = [0u16; 520];
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr().cast(), 0) };
    let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    if ok != 0 && len > 0 && path.is_file() {
        return Some(path);
    }
    // Copia que Windows guarda de las presentaciones y de los fondos sincronizados.
    let copy = PathBuf::from(std::env::var_os("APPDATA")?).join("Microsoft/Windows/Themes/TranscodedWallpaper");
    copy.is_file().then_some(copy)
}

#[cfg(not(windows))]
fn wallpaper() -> Option<PathBuf> {
    // GNOME y derivados. En otros escritorios se usa la aurora propia.
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.background", "picture-uri"])
        .output()
        .ok()?;
    let uri = String::from_utf8(out.stdout).ok()?;
    let path = PathBuf::from(uri.trim().trim_matches('\'').strip_prefix("file://")?);
    path.is_file().then_some(path)
}

pub fn animations_enabled() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
        let mut on = 1i32;
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        on != 0
    }
    #[cfg(not(windows))]
    true
}

#[derive(Default)]
struct Loader {
    key: Option<Key>,
    ready: Option<Wall>,
}

/// Textura del cristal y carga del fondo en segundo plano.
pub struct Glass {
    wall: Wall,
    texture: Option<(TextureHandle, bool)>,
    loader: Arc<Mutex<Loader>>,
}

impl Glass {
    pub fn new() -> Self {
        Glass { wall: Wall::fallback(), texture: None, loader: Default::default() }
    }

    pub fn accent(&self) -> Option<(f32, f32)> {
        self.wall.accent
    }

    /// Lee el fondo si cambió desde la última vez.
    pub fn refresh(&self, ctx: &egui::Context) {
        let (loader, ctx) = (self.loader.clone(), ctx.clone());
        std::thread::spawn(move || {
            let Some(path) = wallpaper() else { return };
            let key = (path.clone(), path.metadata().and_then(|m| m.modified()).ok());
            {
                let mut l = loader.lock().unwrap_or_else(|e| e.into_inner());
                if l.key.as_ref() == Some(&key) {
                    return;
                }
                l.key = Some(key);
            }
            let img = image::ImageReader::open(&path)
                .and_then(|r| r.with_guessed_format())
                .ok()
                .and_then(|r| r.decode().ok());
            if let Some(img) = img {
                loader.lock().unwrap_or_else(|e| e.into_inner()).ready = Some(Wall::from_image(&img));
                ctx.request_repaint();
            }
        });
    }

    /// Devuelve `true` si cambió el fondo y hay que recalcular los colores.
    pub fn poll(&mut self) -> bool {
        let Some(w) = self.loader.lock().unwrap_or_else(|e| e.into_inner()).ready.take() else { return false };
        self.wall = w;
        self.texture = None;
        true
    }

    /// Dibuja una isla: sombra, cristal y borde.
    pub fn island(&mut self, ui: &Ui, rect: Rect, radius: u8) {
        let ctx = ui.ctx();
        let dark = pal().dark;
        if self.texture.as_ref().is_none_or(|t| t.1 != dark) {
            let t = ctx.load_texture("cristal", self.wall.render(dark), egui::TextureOptions::LINEAR);
            self.texture = Some((t, dark));
        }
        let Some((texture, _)) = &self.texture else { return };
        // Cada isla muestra el trozo de fondo que tiene detrás: al mover la ventana, cambia.
        let (origin, monitor) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect.map_or(pos2(0.0, 0.0), |r| r.min), v.monitor_size.unwrap_or(vec2(1920.0, 1080.0)))
        });
        let uv = |p: egui::Pos2| {
            let f = |a: f32, size: f32| (a / size.max(1.0)).clamp(0.0, 1.0);
            pos2(f(origin.x.rem_euclid(monitor.x) + p.x, monitor.x), f(origin.y.rem_euclid(monitor.y) + p.y, monitor.y))
        };
        let shadow = Shadow {
            offset: [0, 5],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 120 } else { 50 }),
        };
        let p = ui.painter();
        p.add(shadow.as_shape(rect, radius));
        let uv = Rect::from_min_max(uv(rect.min), uv(rect.max));
        p.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(texture.id(), uv));
        p.rect_stroke(rect, radius, Stroke::new(1.0, pal().line), StrokeKind::Inside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(c: [u8; 3]) -> Wall {
        Wall::from_image(&image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(64, 36, image::Rgb(c))))
    }

    fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
        let l = |c: [u8; 3]| {
            let f = |v: u8| egui::ecolor::linear_f32_from_gamma_u8(v);
            0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
        };
        let (a, b) = (l(a) + 0.05, l(b) + 0.05);
        a.max(b) / a.min(b)
    }

    /// El texto debe ser legible con cualquier fondo de pantalla, en ambos temas.
    #[test]
    fn contraste_garantizado() {
        let walls = [[255, 255, 255], [0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [128, 128, 128]];
        for w in walls {
            for dark in [true, false] {
                let wall = solid(w);
                let bg = wall.render(dark).pixels()[1000];
                let bg = [bg.r(), bg.g(), bg.b()];
                let p = crate::theme::Palette::new(dark, wall.accent);
                let c = |c: Color32| [c.r(), c.g(), c.b()];
                assert!(contrast(c(p.text), bg) >= 7.0, "texto {w:?} {dark}");
                assert!(contrast(c(p.dim), bg) >= 4.0, "secundario {w:?} {dark} {}", contrast(c(p.dim), bg));
                assert!(contrast(c(p.on_accent), c(p.accent)) >= 4.5, "botón {w:?} {dark}");
            }
        }
    }

    #[test]
    fn acento_sigue_al_fondo() {
        assert!(solid([128, 128, 128]).accent.is_none(), "un fondo gris usa el acento propio");
        let (h, _) = solid([20, 60, 220]).accent.unwrap();
        assert!((h - 0.63).abs() < 0.04, "{h}");
    }
}
