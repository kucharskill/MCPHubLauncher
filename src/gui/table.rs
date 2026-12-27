use crate::dashboard::{State, duration};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use winsafe::{
    self as w, co,
    gui::{self, Horz, Vert, dpi},
    prelude::*,
};

type Cells = [String; 8];
#[derive(Clone, Copy, PartialEq, Default)]
struct Sort {
    column: i32,
    ascending: bool,
}
fn rows(state: &State, sort: Sort) -> Vec<Cells> {
    let mut rows: Vec<_> = state.rows.iter().collect();
    rows.sort_unstable_by(|(a, x), (b, y)| {
        let order = match sort.column {
            1 => a.0.cmp(&b.0),
            2 => a.1.cmp(&b.1),
            3 => x.ok.cmp(&y.ok),
            4 => x.errors.cmp(&y.errors),
            5 => x.running.cmp(&y.running),
            6 => x.last.cmp(&y.last),
            7 => x.average().cmp(&y.average()),
            _ => x.order.cmp(&y.order),
        };
        (if sort.ascending {
            order
        } else {
            order.reverse()
        })
        .then_with(|| a.cmp(b))
    });
    rows.into_iter()
        .map(|((integration, name), r)| {
            let fmt = |t: std::time::Duration| duration(t.as_secs_f64() * 1000.);
            [
                r.time.clone(),
                integration.clone(),
                name.clone(),
                r.ok.to_string(),
                r.errors.to_string(),
                r.running.to_string(),
                r.last.map(fmt).unwrap_or_default(),
                r.last.map(|_| fmt(r.average())).unwrap_or_default(),
            ]
        })
        .collect()
}
#[derive(Default)]
struct View {
    seq: u64,
    sort: Sort,
    cells: Vec<Cells>,
}
pub struct Table {
    list: gui::ListView,
    sort: Rc<Cell<Sort>>,
    view: Rc<RefCell<View>>,
}
impl Table {
    pub fn new(wnd: &gui::WindowMain) -> Self {
        let list = gui::ListView::new(
            wnd,
            gui::ListViewOpts {
                position: dpi(16, 118),
                size: dpi(1008, 382),
                columns: &[
                    ("Last use", 92),
                    ("Integration", 190),
                    ("Operation", 270),
                    ("OK", 74),
                    ("Errors", 80),
                    ("Running", 88),
                    ("Last", 90),
                    ("Average", 95),
                ],
                control_style: co::LVS::REPORT | co::LVS::SINGLESEL,
                control_ex_style: co::LVS_EX::FULLROWSELECT | co::LVS_EX::DOUBLEBUFFER,
                resize_behavior: (Horz::Resize, Vert::Resize),
                ..Default::default()
            },
        );
        let sort = Rc::new(Cell::new(Sort::default()));
        let key = sort.clone();
        list.on().lvn_column_click(move |e| {
            let old = key.get();
            key.set(Sort {
                column: e.iSubItem,
                ascending: if e.iSubItem == old.column {
                    !old.ascending
                } else {
                    matches!(e.iSubItem, 1 | 2)
                },
            });
            Ok(())
        });
        let view = Rc::new(RefCell::new(View::default()));
        let data = view.clone();
        list.on().nm_custom_draw(move |e| {
            match e.mcd.dwDrawStage {
                co::CDDS::PREPAINT => return Ok(co::CDRF::NOTIFYITEMDRAW),
                co::CDDS::ITEMPREPAINT => return Ok(co::CDRF::NOTIFYSUBITEMDRAW),
                stage if stage == co::CDDS::ITEMPREPAINT | co::CDDS::SUBITEM => {
                    let col = e.iSubItem as usize;
                    if let Some(row) = data.borrow().cells.get(e.mcd.dwItemSpec)
                        && (3..=5).contains(&col)
                        && row[col] != "0"
                    {
                        e.clrText = match col {
                            3 => w::COLORREF::from_rgb(0, 115, 74),
                            4 => w::COLORREF::from_rgb(184, 40, 44),
                            _ => w::COLORREF::from_rgb(0, 95, 175),
                        };
                    }
                }
                _ => {}
            }
            Ok(co::CDRF::DODEFAULT)
        });
        Self { list, sort, view }
    }
    pub fn refresh(&self, state: &State) -> w::AnyResult<()> {
        let sort = self.sort.get();
        let old = self.view.borrow();
        if old.seq == state.sequence && old.sort == sort {
            return Ok(());
        }
        let cells = rows(state, sort);
        let items = self.list.items();
        for (i, row) in cells.iter().enumerate() {
            if let Some(previous) = old.cells.get(i) {
                for (j, text) in row.iter().enumerate() {
                    if text != &previous[j] {
                        items.get(i as u32).set_text(j as u32, text)?;
                    }
                }
            } else {
                items.add(row, None, ())?;
            }
        }
        drop(old);
        self.view.replace(View {
            seq: state.sequence,
            sort,
            cells,
        });
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::Row;
    #[test]
    fn numeric_sort_and_latest() {
        let mut s = State::default();
        for (id, ok, order) in [("alpha", 12, 1), ("beta", 2, 2)] {
            s.rows.insert(
                ("integration".into(), id.into()),
                Row {
                    ok,
                    order,
                    ..Default::default()
                },
            );
        }
        assert_eq!(rows(&s, Sort::default())[0][2], "beta");
        assert_eq!(
            rows(
                &s,
                Sort {
                    column: 3,
                    ascending: false
                }
            )[0][2],
            "alpha"
        );
    }
}
