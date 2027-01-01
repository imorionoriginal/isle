//! Dwindle tiling: every new window splits the one it lands on.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }
    pub fn inset(self, d: i32) -> Self {
        Rect::new(self.x + d, self.y + d, (self.w - 2 * d).max(1), (self.h - 2 * d).max(1))
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn center(self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

type Id = isize;

#[derive(Clone, Debug)]
enum Kind {
    Leaf(Id),
    /// `side`: children sit side by side; otherwise they are stacked.
    Split { side: bool, ratio: f32, a: usize, b: usize },
}

#[derive(Clone, Debug)]
struct Node {
    parent: Option<usize>,
    kind: Kind,
}

#[derive(Clone, Debug, Default)]
pub struct Tree {
    nodes: Vec<Option<Node>>,
    root: Option<usize>,
}

const MIN_RATIO: f32 = 0.1;

impl Tree {
    fn add(&mut self, n: Node) -> usize {
        match self.nodes.iter().position(|n| n.is_none()) {
            Some(i) => {
                self.nodes[i] = Some(n);
                i
            }
            None => {
                self.nodes.push(Some(n));
                self.nodes.len() - 1
            }
        }
    }
    fn node(&self, i: usize) -> &Node {
        self.nodes[i].as_ref().expect("live node")
    }
    fn node_mut(&mut self, i: usize) -> &mut Node {
        self.nodes[i].as_mut().expect("live node")
    }
    fn find(&self, id: Id) -> Option<usize> {
        self.nodes.iter().position(|n| matches!(n, Some(Node { kind: Kind::Leaf(l), .. }) if *l == id))
    }
    pub fn contains(&self, id: Id) -> bool {
        self.find(id).is_some()
    }
    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }
    pub fn ids(&self) -> Vec<Id> {
        self.boxes(Rect::new(0, 0, 1000, 1000)).into_iter().map(|(i, _)| i).collect()
    }

    /// Raw boxes without gaps, in tree order.
    fn walk(&self, i: usize, r: Rect, out: &mut Vec<(usize, Rect)>) {
        out.push((i, r));
        if let Kind::Split { side, ratio, a, b } = self.node(i).kind {
            let (ra, rb) = if side {
                let w = (r.w as f32 * ratio).round() as i32;
                (Rect::new(r.x, r.y, w, r.h), Rect::new(r.x + w, r.y, r.w - w, r.h))
            } else {
                let h = (r.h as f32 * ratio).round() as i32;
                (Rect::new(r.x, r.y, r.w, h), Rect::new(r.x, r.y + h, r.w, r.h - h))
            };
            self.walk(a, ra, out);
            self.walk(b, rb, out);
        }
    }
    fn all(&self, area: Rect) -> Vec<(usize, Rect)> {
        let mut v = vec![];
        if let Some(r) = self.root {
            self.walk(r, area, &mut v);
        }
        v
    }
    fn boxes(&self, area: Rect) -> Vec<(Id, Rect)> {
        self.all(area)
            .into_iter()
            .filter_map(|(i, r)| match self.node(i).kind {
                Kind::Leaf(id) => Some((id, r)),
                _ => None,
            })
            .collect()
    }
    /// Final window rectangles. Like Hyprland, `gap_in` surrounds each window
    /// and `gap_out` is the distance to the edge of the area.
    pub fn rects(&self, area: Rect, gap_in: i32, gap_out: i32) -> Vec<(Id, Rect)> {
        self.boxes(area.inset(gap_out - gap_in)).into_iter().map(|(i, r)| (i, r.inset(gap_in))).collect()
    }

    /// Splits the leaf under `at` (or `target`), and puts the window on the side of `at`.
    pub fn insert(&mut self, id: Id, target: Option<Id>, at: Option<(i32, i32)>, area: Rect) {
        if self.contains(id) {
            return;
        }
        let Some(root) = self.root else {
            self.root = Some(self.add(Node { parent: None, kind: Kind::Leaf(id) }));
            return;
        };
        let all = self.all(area);
        let leaf = |i: usize| matches!(self.node(i).kind, Kind::Leaf(_));
        let spot = target
            .and_then(|t| self.find(t))
            .or_else(|| at.and_then(|(x, y)| all.iter().find(|(i, r)| leaf(*i) && r.contains(x, y)).map(|v| v.0)))
            .or_else(|| all.iter().rev().find(|(i, _)| leaf(*i)).map(|v| v.0))
            .unwrap_or(root);
        let r = all.iter().find(|v| v.0 == spot).map(|v| v.1).unwrap_or(area);
        let side = r.w >= r.h;
        let first = at.is_some_and(|(x, y)| r.contains(x, y) && if side { x < r.x + r.w / 2 } else { y < r.y + r.h / 2 });
        let parent = self.node(spot).parent;
        let new = self.add(Node { parent: None, kind: Kind::Leaf(id) });
        let (a, b) = if first { (new, spot) } else { (spot, new) };
        let split = self.add(Node { parent, kind: Kind::Split { side, ratio: 0.5, a, b } });
        self.node_mut(new).parent = Some(split);
        self.node_mut(spot).parent = Some(split);
        self.relink(parent, spot, split);
    }

    fn relink(&mut self, parent: Option<usize>, old: usize, new: usize) {
        match parent {
            None => self.root = Some(new),
            Some(p) => {
                if let Kind::Split { a, b, .. } = &mut self.node_mut(p).kind {
                    if *a == old {
                        *a = new
                    } else if *b == old {
                        *b = new
                    }
                }
            }
        }
    }

    pub fn remove(&mut self, id: Id) -> bool {
        let Some(i) = self.find(id) else { return false };
        match self.node(i).parent {
            None => self.root = None,
            Some(p) => {
                let Kind::Split { a, b, .. } = self.node(p).kind else { return false };
                let other = if a == i { b } else { a };
                let grand = self.node(p).parent;
                self.node_mut(other).parent = grand;
                self.relink(grand, p, other);
                self.nodes[p] = None;
            }
        }
        self.nodes[i] = None;
        true
    }

    pub fn swap(&mut self, x: Id, y: Id) -> bool {
        match (self.find(x), self.find(y)) {
            (Some(i), Some(j)) if i != j => {
                self.node_mut(i).kind = Kind::Leaf(y);
                self.node_mut(j).kind = Kind::Leaf(x);
                true
            }
            _ => false,
        }
    }

    pub fn neighbor(&self, id: Id, dir: Dir, area: Rect) -> Option<Id> {
        let b = self.boxes(area);
        let me = b.iter().find(|v| v.0 == id)?.1;
        pick(me, dir, b.iter().copied().filter(|v| v.0 != id))
    }

    /// Changes the split the window belongs to.
    pub fn ratio(&mut self, id: Id, delta: f32) -> bool {
        let Some(p) = self.find(id).and_then(|i| self.node(i).parent) else { return false };
        if let Kind::Split { ratio, .. } = &mut self.node_mut(p).kind {
            *ratio = (*ratio + delta).clamp(MIN_RATIO, 1.0 - MIN_RATIO);
        }
        true
    }

    /// Moves the edges of a window by pixels. `right`/`bottom` say which edge is held.
    pub fn drag_edge(&mut self, id: Id, dx: i32, dy: i32, right: bool, bottom: bool, area: Rect) {
        let all = self.all(area);
        let Some(leaf) = self.find(id) else { return };
        for (axis_side, delta, far) in [(true, dx, right), (false, dy, bottom)] {
            if delta == 0 {
                continue;
            }
            // Nearest split on this axis whose divider is the held edge; else any on this axis.
            let mut fallback = None;
            let mut hit = None;
            let mut child = leaf;
            while let Some(p) = self.node(child).parent {
                if let Kind::Split { side, a, .. } = self.node(p).kind {
                    if side == axis_side {
                        if (a == child) == far {
                            hit = Some(p);
                            break;
                        }
                        fallback.get_or_insert(p);
                    }
                }
                child = p;
            }
            if let Some(p) = hit.or(fallback) {
                let r = all.iter().find(|v| v.0 == p).map(|v| v.1).unwrap_or(area);
                let len = if axis_side { r.w } else { r.h }.max(1) as f32;
                if let Kind::Split { ratio, .. } = &mut self.node_mut(p).kind {
                    *ratio = (*ratio + delta as f32 / len).clamp(MIN_RATIO, 1.0 - MIN_RATIO);
                }
            }
        }
    }
}

/// Closest box in a direction, preferring the ones that overlap on the other axis.
pub fn pick(me: Rect, dir: Dir, others: impl Iterator<Item = (Id, Rect)>) -> Option<Id> {
    let (cx, cy) = me.center();
    others
        .enumerate()
        .filter_map(|(order, (id, r))| {
            let (x, y) = r.center();
            let (ahead, side, overlap) = match dir {
                Dir::Left => (cx - x, (cy - y).abs(), r.y < me.y + me.h && me.y < r.y + r.h),
                Dir::Right => (x - cx, (cy - y).abs(), r.y < me.y + me.h && me.y < r.y + r.h),
                Dir::Up => (cy - y, (cx - x).abs(), r.x < me.x + me.w && me.x < r.x + r.w),
                Dir::Down => (y - cy, (cx - x).abs(), r.x < me.x + me.w && me.x < r.x + r.w),
            };
            // Rounded, so that a one pixel difference does not beat the tree order.
            (ahead > 0).then_some((!overlap, (ahead + side) / 8, order, id))
        })
        .min()
        .map(|v| v.3)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Rect = Rect::new(0, 46, 1920, 1034);

    fn tree(n: isize) -> Tree {
        let mut t = Tree::default();
        for i in 1..=n {
            t.insert(i, (i > 1).then_some(i - 1), None, A);
        }
        t
    }
    #[test]
    fn dwindles_like_hyprland() {
        let r = tree(3).rects(A, 6, 12);
        assert_eq!(r[0], (1, Rect::new(12, 58, 942, 1010)));
        assert_eq!(r[1].1.x, 966);
        assert_eq!(r[1].1.w, 942);
        assert_eq!(r[1].1.x, r[2].1.x);
        assert_eq!(r[2].1.y - (r[1].1.y + r[1].1.h), 12);
    }
    #[test]
    fn never_overlaps_and_fills() {
        for n in 1..9 {
            let b = tree(n).boxes(A);
            assert_eq!(b.iter().map(|v| v.1.w as i64 * v.1.h as i64).sum::<i64>(), A.w as i64 * A.h as i64);
        }
    }
    #[test]
    fn cursor_side_decides_order() {
        let mut t = tree(1);
        t.insert(2, Some(1), Some((100, 300)), A);
        assert_eq!(t.ids(), vec![2, 1]);
    }
    #[test]
    fn remove_in_any_order_keeps_a_valid_tree() {
        for order in [[1, 2, 3, 4], [4, 3, 2, 1], [2, 4, 1, 3], [3, 1, 4, 2]] {
            let mut t = tree(4);
            for (k, i) in order.iter().enumerate() {
                assert!(t.remove(*i));
                assert_eq!(t.ids().len(), 3 - k);
            }
            assert!(t.is_empty());
            t.insert(9, None, None, A);
            assert_eq!(t.rects(A, 6, 12)[0].1, A.inset(12));
        }
    }
    #[test]
    fn neighbors_and_swap() {
        let mut t = tree(3);
        assert_eq!(t.neighbor(1, Dir::Right, A), Some(2));
        assert_eq!(t.neighbor(2, Dir::Down, A), Some(3));
        assert_eq!(t.neighbor(3, Dir::Left, A), Some(1));
        assert_eq!(t.neighbor(1, Dir::Left, A), None);
        t.swap(1, 3);
        assert_eq!(t.ids(), vec![3, 2, 1]);
    }
    #[test]
    fn dragging_moves_the_held_edge() {
        let mut t = tree(3);
        t.drag_edge(1, 96, 0, true, true, A);
        assert_eq!(t.boxes(A)[0].1.w, 1056);
        t.drag_edge(3, -96, 0, false, true, A); // left edge of a window on the right
        assert_eq!(t.boxes(A)[0].1.w, 960);
        t.drag_edge(3, 0, 5000, true, false, A);
        assert!(t.boxes(A)[2].1.h > 50);
    }
}
