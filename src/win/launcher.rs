//! Search: type over a dark horizon. A light follows the caret, and the chosen
//! row opens up instead of getting a box. Without a query the open windows and
//! the first apps stand on a shelf.
use super::gfx::*;
use super::overlay::*;
use super::ui::*;
use crate::core::search;

const WIDTH: f32 = 640.0;
const HEAD: f32 = 92.0;
const ROW: f32 = 44.0;
/// What the chosen row has more than the others.
const MORE: f32 = 30.0;
const SHELF: f32 = 128.0;
const PLACES: usize = 7;

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    App(String),
    Window(isize),
    Copy(String),
    Web(String),
    Run(String),
}
impl Pick {
    /// What it is, and what Enter does with it.
    fn words(&self) -> (&'static str, &'static str) {
        match self {
            Pick::App(_) => ("App", "Open"),
            Pick::Window(_) => ("Open window", "Switch"),
            Pick::Copy(_) => ("Result", "Copy"),
            Pick::Web(_) => ("On the web", "Search"),
            Pick::Run(_) => ("Command", "Run"),
        }
    }
}
pub struct Row {
    /// Key of an app icon, or `isle-icon:` and the name of a symbol.
    pub icon: String,
    pub name: String,
    pub pick: Pick,
}
impl Row {
    fn symbol(icon: &str, name: &str, pick: Pick) -> Row {
        Row { icon: format!("isle-icon:{icon}"), name: name.into(), pick }
    }
}

/// Everything that fits the query, best first. `windows` are handle, title and icon.
pub fn find(query: &str, st: &St, windows: &[(isize, String, String)]) -> Vec<Row> {
    let q = query.trim();
    let window = |w: &(isize, String, String)| Row { icon: w.2.clone(), name: w.1.clone(), pick: Pick::Window(w.0) };
    let app = |a: &super::services::AppItem| Row { icon: a.id.clone(), name: a.name.clone(), pick: Pick::App(a.id.clone()) };
    if q.is_empty() {
        return windows.iter().filter(|w| !w.1.is_empty()).map(window).chain(st.apps.iter().map(app)).take(PLACES).collect();
    }

    // An app wins over a window with the same name by a hair.
    let apps = st.apps.iter().filter_map(|a| Some((search::fuzzy(q, &a.name)?, app(a))));
    let open = windows.iter().filter_map(|w| Some((search::fuzzy(q, &w.1)? - 6, window(w))));
    let mut found: Vec<(i32, Row)> = apps.chain(open).collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    // Scattered letters are noise next to a real match.
    let best = found.first().map_or(0, |f| f.0);
    found.retain(|f| f.0 * 3 >= best);

    let mut rows = vec![];
    if q.starts_with('>') || q.contains(['\\', '/']) && search::calc(q).is_none() {
        let c = q.trim_start_matches('>').trim();
        if !c.is_empty() {
            rows.push(Row::symbol("terminal", c, Pick::Run(c.into())));
        }
    }
    if let Some(v) = search::calc(q) {
        let v = search::format_number(v);
        rows.push(Row::symbol("equal", &v, Pick::Copy(v.clone())));
    }
    rows.extend(found.into_iter().map(|f| f.1));
    rows.truncate(PLACES);
    rows.push(Row::symbol("travel_explore", q, Pick::Web(q.into())));
    rows
}

fn picture(cv: &Cv, pics: &mut Pics, st: &St, row: &Row, q: R, a: f32) {
    match row.icon.strip_prefix("isle-icon:") {
        Some(n) => cv.icon(n, q.x + q.w / 2.0, q.y + q.h / 2.0, q.w * 0.84, false, light(), a),
        None => app_icon(cv, pics, st, &row.icon, &row.name, q, a),
    }
}

impl Overlay {
    pub(super) fn paint_search(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, p: f32, now: f64) {
        let (w, h) = self.l.size();
        cv.fill(r(0.0, 0.0, w, h), 0.0, 0, 0.3);
        let asked = !self.query.trim().is_empty();
        let body = match (self.rows.len(), asked) {
            (0, _) => 0.0,
            (_, false) => SHELF,
            (n, true) => n as f32 * ROW + MORE + 20.0,
        };
        let bh = HEAD + self.ani.to("body", body, 340.0);
        let q = r((w - WIDTH) / 2.0, h * 0.2 + 22.0 * (1.0 - p), WIDTH, bh);
        cv.island(q, 28.0, 0.8);
        self.hits.push((q, Hit::Nothing));

        // The question, and the light under its end.
        let (left, line, room) = (q.x + 34.0, q.y + HEAD, WIDTH - 68.0);
        let wide = cv.g.measure(&self.query, 28.0, 350);
        let shift = (wide - room + 4.0).max(0.0);
        let caret = self.ani.to("caret", wide - shift, 140.0) + left;
        cv.clip(r(q.x, q.y, q.w, HEAD), |cv| {
            cv.glow(q, 28.0, (caret, line), (250.0, 84.0), accent(), 0.5 * p);
        });
        cv.ray(r(q.x, line - 1.0, q.w, 1.0), fg(), [0.0, 0.13, 0.0]);
        cv.ray(r((caret - 150.0).max(q.x), line - 1.0, (caret + 150.0).min(q.x + q.w) - (caret - 150.0).max(q.x), 1.0), light(), [0.0, 0.95 * p, 0.0]);
        if self.query.is_empty() {
            cv.text("Where to?", left + 3.0, q.y + 48.0, 28.0, 350, dim(), 0.42, Align::Left, room);
        } else {
            let text = self.query.clone();
            cv.clip(r(left - 1.0, q.y, room + 4.0, HEAD), |cv| {
                cv.text(&text, left - shift, q.y + 48.0, 28.0, 350, fg(), 1.0, Align::Left, 1e5);
            });
        }
        let beat = (now - self.opened).max(0.0);
        if (beat / 530.0) as u32 % 2 == 0 {
            cv.fill(r(caret, q.y + 32.0, 2.0, 32.0), 1.0, light(), 1.0);
        }
        self.wake = self.wake.min(now + 530.0 - beat % 530.0);

        // The pointer chooses only when it really moves.
        let m = self.l.mouse;
        let moved = m != self.pointer && self.pointer.0 > -1e3;
        self.pointer = m;

        cv.clip(r(q.x, line, q.w, (bh - HEAD).max(0.0)), |cv| {
            if asked {
                self.list(cv, pics, st, q, line + 10.0, moved);
            } else {
                self.shelf(cv, pics, st, q, line, p, moved);
            }
        });
    }

    fn list(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, q: R, top: f32, moved: bool) {
        let m = self.l.mouse;
        let mut y = top;
        for (i, row) in self.rows.iter().enumerate() {
            let on = self.ani.to(format!("row{i}"), (i == self.sel) as u8 as f32, 260.0);
            let c = r(q.x, y, q.w, ROW + MORE * on);
            y += c.h;
            if moved && c.has(m.0, m.1) && self.sel != i {
                self.sel = i;
                self.ani.busy = true;
            }
            let cy = c.y + c.h / 2.0;
            // Light falls in from the left edge.
            cv.glow(c, 0.0, (c.x, cy), (c.w * 0.8, c.h * 0.56), accent(), 0.6 * on);
            cv.fill(r(c.x, cy - 17.0 * on, 2.5, 34.0 * on), 1.2, light(), on);
            let s = lerp(24.0, 44.0, on);
            picture(cv, pics, st, row, r(q.x + 56.0 - s / 2.0, cy - s / 2.0, s, s), lerp(0.8, 1.0, on));
            let (x, k) = (q.x + lerp(86.0, 96.0, on), lerp(0.75, 1.0, on));
            let ny = cy - 9.0 * on;
            cv.zoom(x, ny, k, k, |cv| {
                cv.text(&row.name, x, ny, 20.0, 450, fg(), lerp(0.72, 1.0, on), Align::Left, 400.0 / k);
            });
            let (what, does) = row.pick.words();
            cv.fade(on, |cv| {
                cv.text(what, x, cy + 15.0, 12.0, 400, dim(), 0.7, Align::Left, 300.0);
                cv.text(does, q.x + q.w - 54.0, cy, 13.0, 500, light(), 1.0, Align::Right, 90.0);
                cv.icon("keyboard_return", q.x + q.w - 36.0, cy, 18.0, false, light(), 1.0);
            });
            self.hits.push((c, Hit::Row(i)));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn shelf(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, q: R, top: f32, p: f32, moved: bool) {
        let m = self.l.mouse;
        let cell = (q.w - 40.0) / PLACES as f32;
        let from = q.x + (q.w - cell * self.rows.len() as f32) / 2.0;
        for (i, row) in self.rows.iter().enumerate() {
            let c = r(from + i as f32 * cell, top, cell, SHELF);
            if moved && c.has(m.0, m.1) && self.sel != i {
                self.sel = i;
                self.ani.busy = true;
            }
            let on = self.ani.to(format!("place{i}"), (i == self.sel) as u8 as f32, 260.0);
            // They rise one after the other.
            let late = ((p * 1.6 - i as f32 * 0.09).clamp(0.0, 1.0) - 1.0) * -18.0;
            let (cx, cy) = (c.x + cell / 2.0, top + 52.0 - 4.0 * on + late);
            cv.glow(c, 0.0, (cx, top + 84.0), (cell * 0.62, 46.0), accent(), 0.55 * on);
            let s = lerp(40.0, 46.0, on);
            picture(cv, pics, st, row, r(cx - s / 2.0, cy - s / 2.0, s, s), lerp(0.78, 1.0, on));
            cv.text(&row.name, cx, top + 97.0 + late, 12.0, 450, fg(), lerp(0.5, 1.0, on), Align::Center, cell - 10.0);
            self.hits.push((c, Hit::Row(i)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::services::AppItem;

    fn picks(q: &str) -> Vec<Pick> {
        let app = |n: &str| AppItem { name: n.into(), id: n.to_lowercase() };
        let st = St { apps: ["Calculator", "Files", "Notepad", "Paint"].map(app).into(), ..Default::default() };
        let open = [(7, "Notes - Notepad".to_string(), "notepad".to_string()), (8, String::new(), String::new())];
        find(q, &st, &open).into_iter().map(|r| r.pick).collect()
    }

    #[test]
    fn empty_shows_windows_then_apps() {
        let p = picks("  ");
        assert_eq!(p.len(), 5);
        assert_eq!(p[0], Pick::Window(7));
        assert_eq!(p[1], Pick::App("calculator".into()));
    }
    #[test]
    fn best_match_first_and_the_web_last() {
        let p = picks("notepad");
        assert_eq!(p, [Pick::App("notepad".into()), Pick::Window(7), Pick::Web("notepad".into())]);
    }
    #[test]
    fn sums_are_not_commands() {
        assert_eq!(picks("12/4"), [Pick::Copy("3".into()), Pick::Web("12/4".into())]);
        assert_eq!(picks("C:\\x")[0], Pick::Run("C:\\x".into()));
        assert_eq!(picks("> ping me")[0], Pick::Run("ping me".into()));
        assert!(!picks(">").contains(&Pick::Run(String::new())));
    }
}
