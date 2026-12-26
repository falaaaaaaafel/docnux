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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_takes_everything_in_between() {
        assert_eq!(span(Some(2), 5, true, 9), 2..=5);
        assert_eq!(span(Some(5), 2, true, 9), 2..=5);
        assert_eq!(span(Some(5), 2, false, 9), 2..=2);
        assert_eq!(span(None, 2, true, 9), 2..=2);
        // the list got shorter since the last click
        assert_eq!(span(Some(12), 2, true, 9), 2..=2);
    }
}
