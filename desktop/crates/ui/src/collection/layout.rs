//! Where the items of a grid or list lie. Plain arithmetic in logical pixels.

use std::ops::Range;

/// Everything a layout depends on besides the items' heights.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shape {
    pub width: f32,
    pub top: f32,
    pub sides: f32,
    pub bottom: f32,
    /// Cards are at least this wide; `None` gives one column.
    pub min_width: Option<f32>,
    /// And at most this wide, also when the row has room left.
    pub max_width: f32,
    pub max_columns: usize,
    pub gap: f32,
    pub heading: f32,
    /// The space between a section and the next one's heading.
    pub section_gap: f32,
    pub waterfall: bool,
}

impl Shape {
    pub fn columns(&self) -> usize {
        let Some(min_width) = self.min_width else { return 1 };
        let inner = (self.width - self.sides * 2.).max(0.);
        (((inner + self.gap) / (min_width + self.gap)).floor() as usize).clamp(1, self.max_columns.max(1))
    }

    pub fn column_width(&self) -> f32 {
        let columns = self.columns() as f32;
        ((self.width - self.sides * 2. - self.gap * (columns - 1.)) / columns).min(self.max_width).max(1.)
    }
}

/// The order items are shown in while some of them are being dragged.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Arrangement {
    /// Items that are not drawn in their place, in ascending order.
    pub lifted: Vec<usize>,
    pub gap: Option<Gap>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Gap {
    pub section: usize,
    /// The item that follows the gap. Its section's end when that is the last one.
    pub before: usize,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Slot {
    /// `None` is the gap of a drag.
    pub item: Option<usize>,
    pub section: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Slot {
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }
    fn center_x(&self) -> f32 {
        self.x + self.width / 2.
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Heading {
    pub section: usize,
    pub y: f32,
    /// Where the section ends; a stuck heading is pushed out by it.
    pub end: f32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Layout {
    pub slots: Vec<Slot>,
    pub headings: Vec<Heading>,
    pub height: f32,
    pub columns: usize,
    waterfall: bool,
    tallest: f32,
}

impl Layout {
    /// `sections` are the numbers of items in each. `height_of` gets an item and the column width.
    pub fn new(shape: &Shape, sections: &[usize], moved: &Arrangement, mut height_of: impl FnMut(usize) -> f32) -> Self {
        let columns = shape.columns();
        let width = shape.column_width();
        let total: usize = sections.iter().sum();
        let mut layout = Self {
            slots: Vec::with_capacity(total + 1),
            headings: Vec::new(),
            height: 0.,
            columns,
            waterfall: shape.waterfall && columns > 1,
            tallest: 0.,
        };
        let mut y = shape.top;
        let mut first = 0;
        let mut lifted = moved.lifted.iter().copied().peekable();
        for (section, count) in sections.iter().copied().enumerate() {
            if shape.heading > 0. {
                layout.headings.push(Heading { section, y, end: y });
                y += shape.heading;
            }
            let gap = moved.gap.filter(|gap| gap.section == section);
            let start = layout.slots.len();
            let mut filled = vec![y; if layout.waterfall { columns } else { 0 }];
            let mut row_height = 0f32;
            let mut place = |layout: &mut Self, item: Option<usize>, height: f32| {
                let (column, top) = if layout.waterfall {
                    let column = (0..columns).min_by(|a, b| filled[*a].total_cmp(&filled[*b])).unwrap_or(0);
                    let top = filled[column];
                    filled[column] = top + height + shape.gap;
                    (column, top)
                } else {
                    let column = (layout.slots.len() - start) % columns;
                    if column == 0 && layout.slots.len() > start {
                        y += row_height + shape.gap;
                        row_height = 0.;
                    }
                    row_height = row_height.max(height);
                    (column, y)
                };
                layout.tallest = layout.tallest.max(height);
                layout.slots.push(Slot {
                    item,
                    section,
                    x: shape.sides + column as f32 * (width + shape.gap),
                    y: top,
                    width,
                    height,
                });
            };
            for item in first..first + count {
                if let Some(gap) = gap.filter(|gap| gap.before == item) {
                    place(&mut layout, None, gap.height);
                }
                if lifted.next_if_eq(&item).is_some() {
                    continue;
                }
                let height = height_of(item);
                place(&mut layout, Some(item), height);
            }
            if let Some(gap) = gap.filter(|gap| gap.before >= first + count) {
                place(&mut layout, None, gap.height);
            }
            if !layout.waterfall {
                // The cards of a row end at the same height.
                for row in layout.slots[start..].chunks_mut(columns) {
                    let height = row.iter().map(|slot| slot.height).fold(0., f32::max);
                    row.iter_mut().for_each(|slot| slot.height = height);
                }
            }
            if layout.slots.len() > start {
                y = if layout.waterfall {
                    filled.iter().copied().fold(y, f32::max) - shape.gap
                } else {
                    y + row_height
                };
            }
            if let Some(heading) = layout.headings.last_mut().filter(|heading| heading.section == section) {
                heading.end = y;
            }
            first += count;
            if section + 1 < sections.len() {
                y += shape.section_gap;
            }
        }
        layout.height = y + shape.bottom;
        layout
    }

    /// Slots that touch the stretch from `top` to `bottom`, perhaps with a few beside them.
    pub fn visible(&self, top: f32, bottom: f32) -> Range<usize> {
        let start = self.slots.partition_point(|slot| slot.y + self.tallest < top);
        let end = self.slots.partition_point(|slot| slot.y <= bottom);
        start..end.max(start)
    }

    pub fn slot_of(&self, item: usize) -> Option<&Slot> {
        // Without a drag an item's slot has its own index.
        match self.slots.get(item) {
            Some(slot) if slot.item == Some(item) => Some(slot),
            _ => self.slots.iter().find(|slot| slot.item == Some(item)),
        }
    }

    /// The item one line up or down.
    pub fn beside(&self, item: usize, down: bool) -> Option<usize> {
        let from = *self.slot_of(item)?;
        if self.waterfall {
            let mut column = self.slots.iter().filter(|slot| slot.x == from.x && slot.item.is_some());
            return if down {
                column.find(|slot| slot.y > from.y)?.item
            } else {
                column.rfind(|slot| slot.y < from.y)?.item
            };
        }
        let line = if down {
            self.slots.iter().find(|slot| slot.y > from.y)?.y
        } else {
            self.slots.iter().rfind(|slot| slot.y < from.y)?.y
        };
        let distance = |slot: &Slot| (slot.center_x() - from.center_x()).abs();
        self.slots.iter().filter(|slot| slot.y == line).min_by(|a, b| distance(a).total_cmp(&distance(b)))?.item
    }

    /// The first item that begins at or below `y`, or the last one.
    pub fn first_below(&self, y: f32) -> Option<usize> {
        let at = self.slots.partition_point(|slot| slot.y < y).min(self.slots.len().checked_sub(1)?);
        self.slots[at].item
    }

    /// Where something released at `x`, `y` goes: the section and the item it is put before.
    ///
    /// This layout must have the gap still closed when heights differ, and may have it open
    /// when all items are equally high.
    pub fn place_at(&self, x: f32, y: f32, sections: &[usize], equal: bool, lifted: &[usize]) -> (usize, usize) {
        let section = match self.headings.iter().rposition(|heading| heading.y <= y) {
            Some(index) => self.headings[index].section,
            None if self.headings.is_empty() => sections.iter().rposition(|count| *count > 0).unwrap_or(0),
            None => 0,
        };
        let first: usize = sections[..section.min(sections.len())].iter().sum();
        let end = first + sections.get(section).copied().unwrap_or(0);
        let slots: Vec<&Slot> = self.slots.iter().filter(|slot| slot.section == section).collect();
        let passed = |slot: &&&Slot| {
            if equal {
                // The cell under the pointer is the place; cells do not move when the gap does.
                slot.bottom() <= y || (slot.y <= y && slot.x + slot.width < x)
            } else {
                slot.y + slot.height / 2. < y
            }
        };
        let position = slots.iter().take_while(passed).count();
        // Count in items that stay, so an open gap does not shift the result.
        let staying = |item: &usize| lifted.binary_search(item).is_err();
        let before = (first..end).filter(staying).nth(position);
        (section, before.unwrap_or(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(width: f32, min_width: Option<f32>) -> Shape {
        Shape {
            width,
            top: 100.,
            sides: 10.,
            bottom: 20.,
            min_width,
            max_width: f32::INFINITY,
            max_columns: usize::MAX,
            gap: 10.,
            heading: 0.,
            section_gap: 0.,
            waterfall: false,
        }
    }

    #[test]
    fn cards_fill_the_row() {
        let shape = shape(450., Some(100.));
        let layout = Layout::new(&shape, &[9], &Arrangement::default(), |_| 50.);
        assert_eq!(layout.columns, 4);
        assert_eq!(layout.slots[3].x + layout.slots[3].width, 440.);
        assert_eq!(layout.slots[4].y, 160.);
        assert_eq!(layout.height, 100. + 3. * 50. + 2. * 10. + 20.);
        assert_eq!(layout.beside(5, true), Some(8));
        assert_eq!(layout.beside(7, true), Some(8));
        assert_eq!(layout.beside(8, false), Some(4));
        assert_eq!(layout.visible(0., 155.), 0..4);
    }

    #[test]
    fn few_cards_share_the_row_up_to_their_greatest_width_and_end_together() {
        let shape = Shape { max_width: 300., max_columns: 2, ..shape(1020., Some(200.)) };
        assert_eq!((shape.columns(), shape.column_width()), (2, 300.));
        let narrow = Shape { width: 530., ..shape };
        assert_eq!((narrow.columns(), narrow.column_width()), (2, 250.));
        let layout = Layout::new(&narrow, &[3], &Arrangement::default(), |item| [80., 120., 50.][item]);
        let places: Vec<_> = layout.slots.iter().map(|slot| (slot.y, slot.height)).collect();
        assert_eq!(places, [(100., 120.), (100., 120.), (230., 50.)]);
    }

    #[test]
    fn sections_begin_on_their_own_row() {
        let shape = Shape { heading: 30., section_gap: 5., ..shape(230., Some(100.)) };
        let layout = Layout::new(&shape, &[3, 0, 2], &Arrangement::default(), |_| 40.);
        assert_eq!(layout.headings.iter().map(|heading| heading.y).collect::<Vec<_>>(), [100., 225., 260.]);
        assert_eq!(layout.headings[0].end, 220.);
        assert_eq!(layout.slots[3].y, 290.);
        assert_eq!(layout.slots[3].x, 10.);
    }

    #[test]
    fn a_waterfall_fills_the_shortest_column() {
        let shape = Shape { waterfall: true, ..shape(230., Some(100.)) };
        let heights = [100., 20., 30., 40.];
        let layout = Layout::new(&shape, &[4], &Arrangement::default(), |item| heights[item]);
        assert_eq!(layout.slots.iter().map(|slot| (slot.x, slot.y)).collect::<Vec<_>>(), [
            (10., 100.),
            (120., 100.),
            (120., 130.),
            (120., 170.),
        ]);
        assert_eq!(layout.beside(1, true), Some(2));
    }

    #[test]
    fn a_gap_opens_where_the_pointer_is() {
        let shape = shape(120., None);
        let lifted = vec![1];
        let height = |item: usize| if item == 2 { 100. } else { 20. };
        // Differing heights: decided in the layout without a gap, by the middle of each row.
        let closed = Layout::new(&shape, &[4], &Arrangement { lifted: lifted.clone(), gap: None }, height);
        assert_eq!(closed.place_at(50., 101., &[4], false, &lifted), (0, 0));
        assert_eq!(closed.place_at(50., 150., &[4], false, &lifted), (0, 2));
        assert_eq!(closed.place_at(50., 185., &[4], false, &lifted), (0, 3));
        assert_eq!(closed.place_at(50., 900., &[4], false, &lifted), (0, 4));

        // Equal heights: the cell under the pointer, whether the gap is open or not.
        let shape = Shape { min_width: Some(100.), ..shape.clone() };
        let shape = Shape { width: 340., ..shape };
        for gap in [None, Some(Gap { section: 0, before: 5, height: 50. })] {
            let layout = Layout::new(&shape, &[6], &Arrangement { lifted: lifted.clone(), gap }, |_| 50.);
            assert_eq!(layout.place_at(15., 110., &[6], true, &lifted), (0, 0));
            assert_eq!(layout.place_at(180., 170., &[6], true, &lifted), (0, 5));
        }
    }
}
