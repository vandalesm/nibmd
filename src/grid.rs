use rmpv::Value;
use std::collections::HashMap;

#[derive(Default)]
pub struct Grid {
    rows: Vec<Vec<(String, u64)>>,
    attrs: HashMap<u64, (u64, u64, bool)>,
    cursor: (usize, usize),
}

fn num(v: &Value) -> usize {
    v.as_u64().unwrap_or_default() as usize
}
impl Grid {
    pub fn update(&mut self, events: &[Value]) -> bool {
        let mut flush = false;
        for event in events {
            let Some((name, args)) = event.as_array().and_then(|a| a.split_first()) else {
                continue;
            };
            for a in args {
                match name.as_str().unwrap_or("") {
                    "grid_resize" => {
                        self.rows = vec![vec![(" ".into(), 0); num(&a[1])]; num(&a[2])]
                    }
                    "grid_clear" => {
                        for row in &mut self.rows {
                            row.fill((" ".into(), 0))
                        }
                    }
                    "grid_cursor_goto" => self.cursor = (num(&a[1]), num(&a[2])),
                    "hl_attr_define" => {
                        let field = |key: &str| {
                            a[1].as_map()?
                                .iter()
                                .find(|(k, _)| k.as_str() == Some(key))
                                .map(|(_, v)| v)
                        };
                        self.attrs.insert(
                            num(&a[0]) as u64,
                            (
                                field("foreground")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0xdde3ee),
                                field("background")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0x191c20),
                                field("reverse").and_then(Value::as_bool).unwrap_or(false),
                            ),
                        );
                    }
                    "grid_line" => {
                        let mut col = num(&a[2]);
                        let mut id = 0;
                        if let Some(row) = self.rows.get_mut(num(&a[1])) {
                            for cell in a[3].as_array().unwrap() {
                                id = cell[1].as_u64().unwrap_or(id);
                                for _ in 0..cell[2].as_u64().unwrap_or(1) {
                                    if let Some(c) = row.get_mut(col) {
                                        *c = (cell[0].as_str().unwrap_or(" ").into(), id);
                                    }
                                    col += 1;
                                }
                            }
                        }
                    }
                    "grid_scroll" => {
                        let (top, bottom, left, right) =
                            (num(&a[1]), num(&a[2]), num(&a[3]), num(&a[4]));
                        let old = self.rows.clone();
                        for (y, row) in self.rows.iter_mut().enumerate().take(bottom).skip(top) {
                            let src = (y as i64 + a[5].as_i64().unwrap()) as usize;
                            if (top..bottom).contains(&src) {
                                row[left..right].clone_from_slice(&old[src][left..right]);
                            }
                        }
                    }
                    "flush" => flush = true,
                    _ => {}
                }
            }
        }
        flush
    }
    pub fn markup(&self) -> String {
        let mut out = String::new();
        for (y, row) in self.rows.iter().enumerate() {
            if y > 0 {
                out.push('\n')
            }
            let mut prev = None;
            for (x, (s, id)) in row.iter().enumerate() {
                let (mut fg, mut bg, rev) = self
                    .attrs
                    .get(id)
                    .copied()
                    .unwrap_or((0xdde3ee, 0x191c20, false));
                if rev {
                    std::mem::swap(&mut fg, &mut bg)
                }
                if (y, x) == self.cursor {
                    fg = 0x191c20;
                    bg = 0x9ddacb
                }
                if prev != Some((fg, bg)) {
                    if prev.is_some() {
                        out.push_str("</span>")
                    }
                    out.push_str(&format!(
                        "<span foreground='#{fg:06x}' background='#{bg:06x}'>"
                    ));
                    prev = Some((fg, bg));
                }
                out.push_str(&gtk::glib::markup_escape_text(s));
            }
            if prev.is_some() {
                out.push_str("</span>")
            }
        }
        out
    }
}
