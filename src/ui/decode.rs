use crate::app::App;
use crate::i18n::{message, tr, trf};
use crate::ops::{self, Dir, OPS, P};
use crate::theme::{self, icon, pal};
use crate::widgets::{self, Item};
use crate::{commands, decode, secrets};
use eframe::egui::{self, Key, Modifiers, Rect, Ui, vec2};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use zeroize::Zeroize;

#[derive(Default, Clone, Copy, PartialEq, Hash)]
enum Format {
    #[default]
    Auto,
    Text,
    Hex,
    Base64,
}

/// Entrada, operación elegida y resultado ya calculado: solo se repite si algo cambia.
#[derive(Default)]
pub struct Decoder {
    pub input: String,
    pub encode: bool,
    /// Pide enfocar el buscador de operaciones.
    pub searching: bool,
    op: Option<usize>,
    find: String,
    format: Format,
    values: HashMap<usize, Vec<String>>,
    scroll: bool,
    seen: Option<u64>,
    results: Vec<Piece>,
    note: Option<&'static str>,
    error: Option<String>,
    secret: Option<&'static str>,
}

struct Piece {
    label: String,
    text: String,
    /// Formato con el que este resultado vuelve a servir de entrada.
    format: Format,
}

impl Decoder {
    /// Carga un texto para detectar su formato o para codificarlo.
    pub fn open(&mut self, text: &str, encode: bool) {
        self.clear();
        self.input = text.into();
        self.encode = encode;
        self.op = None;
        self.find.clear();
        self.scroll = true;
    }

    pub fn clear(&mut self) {
        self.input.zeroize();
        for p in &mut self.results {
            p.text.zeroize();
        }
        for v in self.values.values_mut().flatten() {
            v.zeroize();
        }
        self.results.clear();
        self.values.clear();
        self.secret = None;
        self.error = None;
        self.format = Format::Auto;
        self.seen = None;
    }

    #[cfg(test)]
    pub fn choose(&mut self, i: usize) {
        self.op = Some(i);
        self.encode = OPS[i].dir == Dir::Encode;
        self.input = "68 6f 6c 61".into();
    }

    fn visible(&self, i: usize) -> bool {
        let op = &OPS[i];
        op.dir == Dir::Both || (op.dir == Dir::Encode) == self.encode
    }

    /// Al cambiar de sentido se conserva la operación contraria: de «To Hex» a «From Hex».
    fn switch(&mut self) {
        self.scroll = true;
        let Some(i) = self.op.filter(|i| !self.visible(*i)) else { return };
        let pairs = [("To ", "From "), ("Encode", "Decode"), ("Encrypt", "Decrypt"), ("serialise", "deserialise")];
        self.op = pairs.iter().flat_map(|(a, b)| [(a, b), (b, a)]).find_map(|(a, b)| {
            let name = OPS[i].name.replacen(a, b, 1);
            OPS.iter().position(|o| o.name == name).filter(|n| *n != i && self.visible(*n))
        });
    }

    fn update(&mut self) {
        let mut h = DefaultHasher::new();
        let args = self.op.map(|i| self.values.entry(i).or_insert_with(|| OPS[i].defaults()).clone());
        (&self.input, self.encode, self.op, self.format, &args).hash(&mut h);
        let key = Some(h.finish());
        if self.seen == key {
            return;
        }
        self.seen = key;
        self.results.clear();
        (self.error, self.note, self.secret) = (None, None, None);
        if self.input.is_empty() {
            return;
        }
        // En automático se prueban muchos formatos: `decode_all` tiene su propio límite.
        let limit = self.op.map_or(64 << 10, |i| OPS[i].limit());
        if self.input.len() > limit {
            self.error = Some(trf("La entrada supera los {} KB", &[&(limit >> 10)]));
            return;
        }
        let piece = |label: &str, text: String| Piece { label: label.into(), text, format: Format::Auto };
        match self.op {
            None if self.encode => {
                let t = &self.input;
                self.results = vec![
                    piece("Base64", decode::to_base64(t)),
                    piece("Base64 UTF-16 (PowerShell -enc)", decode::to_base64_utf16(t)),
                    piece("URL", decode::to_url(t)),
                    piece("HTML", decode::to_html(t)),
                    piece("Hex", decode::to_hex(t)),
                ];
            }
            None => {
                let all = decode::decode_all(&self.input).into_iter();
                self.results = all.map(|d| piece(&label(&d.label), d.text)).collect();
            }
            Some(i) => {
                let op = &OPS[i];
                let (bytes, read) = read(&self.input, self.format, op.binary && op.dir == Dir::Decode);
                self.note = read;
                match bytes.and_then(|b| op.apply(&b, args.as_deref().unwrap_or_default())) {
                    Ok(out) => self.results = present(op.name, out),
                    Err(e) => self.error = Some(message(&e)),
                }
            }
        }
        self.secret = self.results.iter().find_map(|p| secrets::detect(&p.text));
    }
}

/// Traduce cada capa de una etiqueta como «URL → JWT (firma sin verificar)».
pub fn label(s: &str) -> String {
    s.split(" → ").map(tr).collect::<Vec<_>>().join(" → ")
}

/// Bytes de la entrada, y cómo se han leído si no fue como texto.
fn read(input: &str, format: Format, guess: bool) -> (ops::Out, Option<&'static str>) {
    let base64 = || ops::to_bytes(input.as_bytes(), "Base64");
    let looks = |f: fn(char) -> bool| input.chars().all(|c| f(c) || c.is_whitespace());
    let digits = input.chars().filter(|c| !c.is_whitespace()).count();
    match format {
        Format::Hex => (Ok(ops::from_hex(input)), None),
        Format::Base64 => (base64(), None),
        Format::Auto if guess && digits > 0 => {
            if digits % 2 == 0 && looks(|c| c.is_ascii_hexdigit()) {
                (Ok(ops::from_hex(input)), Some("Hex"))
            } else if digits % 4 != 1
                && looks(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '-' | '_'))
            {
                (base64(), Some("Base64"))
            } else {
                (Ok(input.as_bytes().to_vec()), None)
            }
        }
        _ => (Ok(input.as_bytes().to_vec()), None),
    }
}

/// Texto si se puede leer; en hexadecimal si contiene bytes que no se verían.
fn present(name: &str, out: Vec<u8>) -> Vec<Piece> {
    let hidden = |s: &str| s.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
    let text = String::from_utf8(out);
    let mut v = Vec::new();
    match text {
        Ok(t) => {
            let raw = hidden(&t).then(|| ops::hex(t.as_bytes(), " "));
            v.push(Piece { label: name.into(), text: t, format: Format::Text });
            v.extend(raw.map(|h| Piece { label: tr("Los mismos bytes en hex").into(), text: h, format: Format::Hex }));
        }
        Err(e) => {
            let text = ops::hex(e.as_bytes(), " ");
            v.push(Piece { label: trf("{} (bytes en hex)", &[&name]), text, format: Format::Hex });
        }
    }
    v
}

impl App {
    pub fn decode_ui(&mut self, ui: &mut Ui) {
        const RAIL: f32 = 248.0;
        let latest = self.latest();
        ui.horizontal(|ui| {
            let d = &mut self.decoder;
            let sides = [(false, tr("Decodificar")), (true, tr("Codificar"))];
            if widgets::segmented(ui, &sides, &mut d.encode, RAIL) {
                d.switch();
                self.focus = true;
            }
            ui.add_space(6.0);
            let title = self.decoder.op.map_or(tr("Automático"), |i| OPS[i].name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = |t: &str| egui::Button::new(t.to_string()).corner_radius(14).min_size(vec2(0.0, 42.0));
                if ui.add_enabled(!self.decoder.input.is_empty(), button(tr("Vaciar"))).clicked() {
                    self.decoder.input.zeroize();
                    self.focus = true;
                }
                if ui.add_enabled(latest.is_some(), button(tr("Usar lo último copiado"))).clicked() {
                    self.decoder.input = latest.unwrap_or_default();
                }
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(left, |ui| ui.add(egui::Label::new(theme::strong(title, 17.0)).truncate()));
            });
        });
        ui.add_space(4.0);
        // `split` toma dos cierres a la vez: el estado viaja aparte.
        let d = std::cell::RefCell::new(std::mem::take(&mut self.decoder));
        let focus = std::mem::take(&mut self.focus);
        let mut copy = None;
        let ratio = RAIL / (ui.available_width() - 14.0);
        let mut chosen = false;
        widgets::split(
            ui,
            ratio,
            |ui| chosen = d.borrow_mut().list_ui(ui),
            |ui| copy = d.borrow_mut().work_ui(ui, focus),
        );
        self.decoder = d.into_inner();
        self.focus = chosen;
        if let Some(t) = copy {
            self.copy(t, false);
        }
    }
}

impl Decoder {
    /// Buscador y catálogo. Devuelve `true` al elegir una operación.
    fn list_ui(&mut self, ui: &mut Ui) -> bool {
        let id = ui.scope_id().with("buscar operación");
        let mut step = 0;
        let mut enter = false;
        if ui.memory(|m| m.has_focus(id)) {
            let key = |k| ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, k));
            step = key(Key::ArrowDown) as i32 - key(Key::ArrowUp) as i32;
            enter = key(Key::Enter) > 0;
        }
        let hint = trf("Buscar en {} operaciones", &[&(0..OPS.len()).filter(|i| self.visible(*i)).count()]);
        let edit = widgets::input(&mut self.find).id(id).hint_text(hint).align(egui::Align2::LEFT_CENTER);
        let r = ui.add_sized([ui.available_width(), 40.0], edit);
        if std::mem::take(&mut self.searching) {
            r.request_focus();
        }
        self.scroll |= r.changed();

        let found: Vec<usize> = (0..OPS.len())
            .filter(|i| self.visible(*i))
            .filter(|i| commands::matches(&self.find, &format!("{} {}", OPS[*i].name, tr(OPS[*i].group))))
            .collect();
        let mut group = "";
        let mut items = Vec::with_capacity(found.len() + 1);
        items.push(Item { text: tr("Automático"), glyph: icon::WAND, header: None });
        for i in &found {
            let op = &OPS[*i];
            let header = (std::mem::replace(&mut group, op.group) != op.group).then(|| tr(op.group));
            items.push(Item { text: op.name, glyph: "", header });
        }
        let current = self.op.map_or(Some(0), |o| found.iter().position(|i| *i == o).map(|p| p + 1));
        let mut picked = None;
        if step != 0 || enter {
            // Con algo escrito, la primera flecha entra en los resultados y no en «Automático».
            let first = usize::from(!self.find.is_empty() && !found.is_empty());
            let next = current.map_or(first as i32, |c| if c < first { first as i32 } else { c as i32 + step });
            picked = Some(next.clamp(0, items.len() as i32 - 1) as usize);
            self.scroll = true;
        }
        let clicked = widgets::rail(ui, "operaciones", &items, current, std::mem::take(&mut self.scroll));
        if let Some(p) = clicked.or(picked) {
            self.op = p.checked_sub(1).map(|p| found[p]);
            self.scroll = clicked.is_none();
        }
        if found.is_empty() {
            ui.label(theme::dim(tr("Ninguna operación coincide")));
        }
        clicked.is_some() || enter
    }

    /// Parámetros, entrada y resultado. Devuelve lo que haya que copiar.
    fn work_ui(&mut self, ui: &mut Ui, focus: bool) -> Option<String> {
        if let Some(i) = self.op {
            self.params_ui(ui, i);
        }
        let height = (ui.available_height() * 0.36).max(90.0);
        let hint = match (self.op, self.encode) {
            (None, false) => tr("Pega aquí un JWT, Base64, URL, HTML, hex, Base32, binario, Morse o Gzip"),
            _ => tr("Escribe o pega el texto"),
        };
        let size = vec2(ui.available_width(), height);
        ui.allocate_ui(size, |ui| {
            egui::ScrollArea::vertical().id_salt("entrada").max_height(height).show(ui, |ui| {
                let r = ui.add_sized(size, widgets::area(&mut self.input, hint, 4));
                if focus {
                    r.request_focus();
                }
            });
        });
        ui.add_space(4.0);
        self.update();
        let (mut copy, mut chain) = (None, None);
        widgets::card(ui, |ui| {
            if self.results.is_empty() {
                let (g, t, detail) = match &self.error {
                    Some(e) => (icon::WARNING, tr("No se pudo completar"), e.as_str()),
                    None if self.input.is_empty() && self.op.is_none() && !self.encode => {
                        (icon::BRACES, tr("El resultado aparece aquí"), tr("El formato se detecta solo."))
                    }
                    None if self.input.is_empty() => {
                        (icon::BRACES, tr("El resultado aparece aquí"), tr("Se actualiza mientras escribes."))
                    }
                    None => (
                        icon::WARNING,
                        tr("No reconozco este formato"),
                        tr("Comprueba que esté completo o elige la operación en la lista."),
                    ),
                };
                return widgets::empty(ui, g, t, detail);
            }
            egui::ScrollArea::vertical().id_salt("salida").auto_shrink(false).show(ui, |ui| {
                if let Some(f) = self.note {
                    ui.label(theme::dim(trf("La entrada se ha leído como {}", &[&f])).size(12.5));
                }
                for (n, p) in self.results.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_button(ui, icon::COPY, tr("Copiar")).clicked() {
                                copy = Some(p.text.clone());
                            }
                            if widgets::icon_button(ui, icon::UP, tr("Usar como entrada")).clicked() {
                                chain = Some(n);
                            }
                            let left = egui::Layout::left_to_right(egui::Align::Center);
                            ui.with_layout(left, |ui| {
                                ui.add(egui::Label::new(theme::strong(&p.label, 13.5)).truncate());
                            });
                        });
                    });
                    widgets::code(ui, if p.text.is_empty() { tr("(vacío)") } else { &p.text });
                    ui.add_space(4.0);
                }
                if let Some(kind) = self.secret {
                    let text = trf("Contiene un secreto: {}", &[&tr(kind)]);
                    ui.label(egui::RichText::new(text).color(pal().secret));
                }
            });
        });
        if let Some(n) = chain {
            let p = &self.results[n];
            (self.input, self.format) = (p.text.clone(), p.format);
        }
        copy
    }

    /// Rejilla de tres columnas con los parámetros y el formato de la entrada.
    fn params_ui(&mut self, ui: &mut Ui, op: usize) {
        const H: f32 = 56.0;
        const GAP: f32 = 12.0;
        let params = OPS[op].params;
        let values = self.values.entry(op).or_insert_with(|| OPS[op].defaults());
        let rows = (params.len() + 1).div_ceil(3) as f32;
        // Siempre filas enteras: las que falten se alcanzan con una barra a la vista.
        let fit = if ui.available_height() > 560.0 { 4.0 } else { 2.0 };
        let height = rows.min(fit) * H;
        let area = vec2(ui.available_width(), height);
        ui.allocate_ui(area, |ui| {
            if rows > fit {
                ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            }
            egui::ScrollArea::vertical().id_salt(("parámetros", op)).auto_shrink(false).show(ui, |ui| {
                let width = (ui.available_width() - 2.0 * GAP - 10.0) / 3.0;
                let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows * H), egui::Sense::hover());
                let cell = |n: usize| {
                    let at = vec2((n % 3) as f32 * (width + GAP), (n / 3) as f32 * H);
                    Rect::from_min_size(all.min + at, vec2(width, H - 4.0))
                };
                let layout = egui::Layout::top_down(egui::Align::Min);
                for (n, (p, v)) in params.iter().zip(values.iter_mut()).enumerate() {
                    let b = egui::UiBuilder::new().max_rect(cell(n)).layout(layout).id_salt((op, n));
                    ui.scope_builder(b, |ui| param_ui(ui, p, v));
                }
                let b = egui::UiBuilder::new().max_rect(cell(params.len())).layout(layout).id_salt((op, "formato"));
                ui.scope_builder(b, |ui| {
                    caption(ui, tr("Leer la entrada como"));
                    let names = [
                        (Format::Auto, tr("Automático")),
                        (Format::Text, tr("Texto")),
                        (Format::Hex, "Hex"),
                        (Format::Base64, "Base64"),
                    ];
                    let now = names.iter().find(|n| n.0 == self.format).map_or("", |n| n.1);
                    widgets::select(ui, "formato", now, width, |ui| {
                        for (f, name) in names {
                            ui.selectable_value(&mut self.format, f, name);
                        }
                    });
                });
            });
        });
        ui.add_space(2.0);
    }
}

fn caption(ui: &mut Ui, text: &str) {
    ui.spacing_mut().item_spacing.y = 3.0;
    ui.add(egui::Label::new(theme::dim(text).size(12.5)).truncate().selectable(false));
}

fn param_ui(ui: &mut Ui, p: &P, value: &mut String) {
    let width = ui.available_width();
    let field = |ui: &mut Ui, v: &mut String, w: f32| {
        ui.add_sized([w, 34.0], egui::TextEdit::singleline(v).margin(egui::Margin::symmetric(10, 7)));
    };
    let name = tr(p.name());
    if let P::Flag(..) = p {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            let mut on = value == "true";
            if widgets::switch(ui, &mut on, name).changed() {
                *value = on.to_string();
            }
            ui.add(egui::Label::new(name).truncate());
        });
        return;
    }
    caption(ui, name);
    match p {
        P::Flag(..) => {}
        P::Text(..) => field(ui, value, width),
        P::Num(..) => {
            let mut n = value.parse().unwrap_or(0i64);
            if ui.add_sized([width.min(120.0), 34.0], egui::DragValue::new(&mut n).speed(0.1)).changed() {
                *value = n.to_string();
            }
        }
        P::Pick(_, options) => widgets::select(ui, name, &value.clone(), width, |ui| {
            for o in *options {
                ui.selectable_value(value, o.to_string(), *o);
            }
        }),
        P::Preset(_, options) => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                field(ui, value, width - 38.0);
                let r = widgets::icon_button(ui, icon::CARET, tr("Valores habituales"));
                egui::Popup::menu(&r).show(|ui| {
                    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                        for (label, v) in *options {
                            if ui.selectable_label(value == v, *label).clicked() {
                                *value = v.to_string();
                            }
                        }
                    });
                });
            });
        }
        P::Key(_, formats, _) => {
            let (f, v) = value.split_once('|').unwrap_or(("UTF8", ""));
            let (mut f, mut v) = (f.to_string(), v.to_string());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                field(ui, &mut v, width - 88.0);
                widgets::select(ui, "formato", &f.clone(), 84.0, |ui| {
                    for o in *formats {
                        ui.selectable_value(&mut f, o.to_string(), *o);
                    }
                });
            });
            *value = format!("{f}|{v}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(name: &str, input: &str) -> Decoder {
        let i = OPS.iter().position(|o| o.name == name).unwrap();
        let mut d =
            Decoder { input: input.into(), op: Some(i), encode: OPS[i].dir == Dir::Encode, ..Default::default() };
        d.update();
        d
    }

    #[test]
    fn binary_input_is_guessed_and_results_chain() {
        // gzip de «hola», en Base64 y en hex.
        let gz = OPS.iter().find(|o| o.name == "Gzip").unwrap();
        let bytes = gz.apply(b"hola", &gz.defaults()).unwrap();
        for input in [ops::hex(&bytes, " "), String::from_utf8(ops::show(bytes, "Base64").unwrap()).unwrap()] {
            let d = run("Gunzip", &input);
            assert_eq!(d.results[0].text, "hola", "{:?}", d.error);
            assert!(d.note.is_some());
        }
        let mut d = run("Gzip", "hola");
        assert!(d.results[0].format == Format::Hex);
        (d.input, d.format) = (d.results[0].text.clone(), d.results[0].format);
        d.op = OPS.iter().position(|o| o.name == "Gunzip");
        d.update();
        assert_eq!(d.results[0].text, "hola");
        // Un texto normal en XOR no se confunde con Base64.
        assert!(run("XOR", "hola").note.is_none());
    }

    #[test]
    fn switching_side_keeps_the_pair() {
        let mut d = run("To Hex", "a");
        d.encode = false;
        d.switch();
        assert_eq!(OPS[d.op.unwrap()].name, "From Hex");
        d.encode = true;
        d.switch();
        assert_eq!(OPS[d.op.unwrap()].name, "To Hex");
    }

    /// La interfaz calcula en el momento: ninguna operación puede congelarla. Mide con dos tamaños para
    /// estimar cuánto tardaría con la entrada máxima.
    #[test]
    #[ignore = "medición: cargo test --release tiempos -- --ignored --nocapture"]
    fn tiempos() {
        for unit in ["aB3dE5fG", "10110100", "123 45, "] {
            for op in OPS {
                let time = |n: usize| {
                    let t = std::time::Instant::now();
                    let _ = op.apply(unit.repeat(n / 8).as_bytes(), &op.defaults());
                    t.elapsed().as_secs_f64()
                };
                let (a, b) = (time(4 << 10), time(16 << 10));
                let order = (b / a).log(4.0).clamp(1.0, 3.0);
                let full = b * (op.limit() as f64 / 16384.0).powf(order);
                if full > 0.1 && b > 0.0005 {
                    println!("{unit:?} {}: {:.4} s con 16 KB, unos {full:.1} s con el máximo", op.name, b);
                }
            }
        }
    }
}
