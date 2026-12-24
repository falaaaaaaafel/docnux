//! Ticking rows in a list: one by one, a Shift-click for everything since the last click, all of them, or none.
use crate::*;
use std::ops::RangeInclusive;

/// The rows that a click on `i` changes.
fn span(last: Option<usize>, i: usize, shift: bool, len: usize) -> RangeInclusive<usize> {
    match last { Some(l) if shift && l < len => l.min(i)..=l.max(i), _ => i..=i }
}

/// Take in a click on row `i` of the current page, whose list has `len` rows.
pub fn click(ui: &MainWindow, st: &mut State, i: i32, len: usize) -> Option<(usize, RangeInclusive<usize>)> {
    let i = usize::try_from(i).ok().filter(|i| *i < len)?;
    let a = ui.global::<AppState>();
    let last = st.last_click.filter(|(p, _)| *p == a.get_page()).map(|(_, l)| l);
    st.last_click = Some((a.get_page(), i));
    Some((i, span(last, i, a.get_shift(), len)))
}

/// Give a list of files the ticks in `on`, and count what is ticked.
pub fn show_files(rows: ModelRc<FileRow>, on: &[bool]) {
    for (i, on) in on.iter().enumerate() { if let Some(mut r) = rows.row_data(i) { if r.checked != *on { r.checked = *on; rows.set_row_data(i, r); } } }
}

/// Tick copies of duplicates, but never the last one of a group. `group[i]` is the group of row `i`, `None` for its heading.
/// Returns false when something had to stay without a tick.
pub fn tick_copies(group: &[Option<usize>], on: &mut [bool], span: impl Iterator<Item = usize>, to: bool) -> bool {
    let mut free = std::collections::HashMap::<usize, usize>::new();
    for (g, c) in group.iter().zip(on.iter()) { if let Some(g) = g { *free.entry(*g).or_default() += !*c as usize; } }
    let mut all = true;
    for i in span {
        let Some(g) = group[i] else { continue };
        if on[i] == to { continue; }
        let f = free.get_mut(&g).unwrap();
        if to && *f <= 1 { all = false; continue; }
        *f = if to { *f - 1 } else { *f + 1 };
        on[i] = to;
    }
    all
}

/// The ticked copies, each with the copies of its group that have no tick.
pub fn duplicates(rows: &[(usize, Option<(PathBuf, u64)>)], on: &[bool]) -> Vec<clean::Duplicate> {
    let mut stays = std::collections::HashMap::<usize, Vec<PathBuf>>::new();
    for ((g, f), on) in rows.iter().zip(on) { if let (Some((p, _)), false) = (f, on) { stays.entry(*g).or_default().push(p.clone()); } }
    rows.iter().zip(on).filter(|(_, on)| **on).filter_map(|((g, f), _)| f.as_ref().map(|(p, b)| clean::Duplicate { path: p.clone(), bytes: *b, stays: stays.get(g).cloned().unwrap_or_default() })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_copy_knows_what_stays() {
        let f = |g: usize, p: &str| (g, Some((PathBuf::from(p), 7)));
        let v = duplicates(&[(0, None), f(0, "/a"), f(0, "/b"), f(0, "/c"), (1, None), f(1, "/d"), f(1, "/e")], &[false, true, false, true, false, false, true]);
        let got: Vec<(&str, Vec<&str>)> = v.iter().map(|d| (d.path.to_str().unwrap(), d.stays.iter().map(|p| p.to_str().unwrap()).collect())).collect();
        assert_eq!(got, [("/a", vec!["/b"]), ("/c", vec!["/b"]), ("/e", vec!["/d"])]);
    }

    #[test]
    fn shift_takes_everything_in_between() {
        assert_eq!(span(Some(2), 5, true, 9), 2..=5);
        assert_eq!(span(Some(5), 2, true, 9), 2..=5);
        assert_eq!(span(Some(5), 2, false, 9), 2..=2);
        assert_eq!(span(None, 2, true, 9), 2..=2);
        // the list got shorter since the last click
        assert_eq!(span(Some(12), 2, true, 9), 2..=2);
    }

    #[test]
    fn one_copy_always_stays() {
        let g = [None, Some(0), Some(0), Some(0), None, Some(1), Some(1)];
        let mut on = [false; 7];
        assert!(!tick_copies(&g, &mut on, 0..7, true));
        assert_eq!(on, [false, true, true, false, false, true, false]);
        // the one that stays can be another one
        assert!(tick_copies(&g, &mut on, 1..2, false));
        assert!(tick_copies(&g, &mut on, 3..4, true));
        assert_eq!(on, [false, false, true, true, false, true, false]);
        assert!(!tick_copies(&g, &mut on, 1..2, true));
        assert!(tick_copies(&g, &mut on, 0..7, false));
        assert_eq!(on, [false; 7]);
    }
}
