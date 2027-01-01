//! Children followed by their key: they keep their state when they change place,
//! and slide there.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Instant;

use iced::advanced::widget::Tree;

use crate::motion::{Pace, Spring};

const SLIDE: Pace = Pace::new(320, 0.0);
/// Springs want values of the order of one.
const UNIT: f32 = 100.0;

/// The place of a child along the column.
#[derive(Default)]
pub(crate) struct Slide(Option<Spring>);

impl Slide {
    /// Its place in a new layout. It only slides there if children came, left
    /// or moved: when the window is resized, it follows at once.
    pub fn place(&mut self, y: f32, slides: bool, now: Instant) {
        let y = y / UNIT;
        match &mut self.0 {
            Some(spring) if slides || !spring.done(now) => {
                if spring.target() != y {
                    spring.retarget(y, SLIDE.effective(), now);
                }
            }
            place => *place = Some(Spring::rest(y)),
        }
    }

    /// How far it still is from its place.
    pub fn offset(&self, now: Instant) -> f32 {
        self.0
            .map_or(0.0, |spring| (spring.value(now) - spring.target()) * UNIT)
    }

    pub fn done(&self, now: Instant) -> bool {
        self.0.is_none_or(|spring| spring.done(now))
    }
}

/// What is kept for a child, `More` being up to the widget.
pub(crate) struct Kept<K, More> {
    pub key: K,
    pub slide: Slide,
    pub more: More,
}

impl<K, More: Default> Kept<K, More> {
    pub fn new(key: K) -> Self {
        Self {
            key,
            slide: Slide::default(),
            more: More::default(),
        }
    }
}

/// Gives each of the `new` children what was kept under its key. Says whether
/// any came, left or moved.
pub(crate) fn follow<K: Clone + Eq + Hash, More: Default, W>(
    kept: &mut Vec<Kept<K, More>>,
    trees: &mut Vec<Tree>,
    new: &[(K, W)],
    diff: impl Fn(&mut Tree, &W),
    create: impl Fn(&W) -> Tree,
) -> bool {
    let same = kept.len() == new.len() && kept.iter().zip(new).all(|(a, (b, _))| a.key == *b);
    if same {
        for (tree, (_, child)) in trees.iter_mut().zip(new) {
            diff(tree, child);
        }
        return false;
    }
    let mut old: HashMap<K, (Kept<K, More>, Tree)> = kept
        .drain(..)
        .zip(trees.drain(..))
        .map(|(kept, tree)| (kept.key.clone(), (kept, tree)))
        .collect();
    for (key, child) in new {
        let (one, tree) = match old.remove(key) {
            Some((one, mut tree)) => {
                diff(&mut tree, child);
                (one, tree)
            }
            None => (Kept::new(key.clone()), create(child)),
        };
        kept.push(one);
        trees.push(tree);
    }
    true
}
