//! The order the user gives to the things in a list (tabs, rows, buttons) and
//! which ones are hidden. Names are saved, not positions: that way a new
//! version can add things, and whatever no longer exists is ignored.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Arrangement {
    /// The names, in order. Whatever is missing goes after what precedes it by
    /// default.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    /// The ones that aren't shown.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
}

impl Arrangement {
    pub fn is_empty(&self) -> bool {
        self.order.is_empty() && self.hidden.is_empty()
    }

    pub fn shows(&self, id: &str) -> bool {
        !self.hidden.iter().any(|h| h == id)
    }

    pub fn toggle(&mut self, id: &str) {
        if self.shows(id) {
            self.hidden.push(id.to_string());
        } else {
            self.hidden.retain(|h| h != id);
        }
    }

    /// `factory` (in its default order) in the chosen order, hidden ones included.
    pub fn sorted<T: Copy>(&self, factory: &[T], id: impl Fn(T) -> &'static str) -> Vec<T> {
        sorted(&self.order, factory, id)
    }

    /// The same, without the hidden ones.
    pub fn visible<T: Copy>(&self, factory: &[T], id: impl Fn(T) -> &'static str) -> Vec<T> {
        let mut out = self.sorted(factory, &id);
        out.retain(|&t| self.shows(id(t)));
        out
    }

    /// Moves `item` next to `anchor`. `factory` is the whole list, with what isn't
    /// shown now because it isn't installed: that way it keeps its place too.
    pub fn move_next_to<T: Copy + PartialEq>(&mut self, factory: &[T], id: impl Fn(T) -> &'static str, item: T, anchor: T, after: bool) {
        let mut list = self.sorted(factory, &id);
        if !move_next_to(&mut list, item, anchor, after) {
            return;
        }
        // Several lists (the rows of each tab) share `order`.
        self.order.retain(|o| !factory.iter().any(|&t| id(t) == o));
        if list != factory {
            self.order.extend(list.into_iter().map(|t| id(t).to_string()));
        }
    }
}

/// `factory` sorted by `order`; what `order` doesn't name goes after its
/// default neighbor.
pub fn sorted<T: Copy>(order: &[String], factory: &[T], id: impl Fn(T) -> &'static str) -> Vec<T> {
    let mut out: Vec<usize> = Vec::with_capacity(factory.len());
    for name in order {
        if let Some(i) = factory.iter().position(|&t| id(t) == name) {
            if !out.contains(&i) {
                out.push(i);
            }
        }
    }
    for i in 0..factory.len() {
        if !out.contains(&i) {
            let at = if i == 0 { 0 } else { out.iter().position(|&o| o == i - 1).map_or(out.len(), |p| p + 1) };
            out.insert(at, i);
        }
    }
    out.into_iter().map(|i| factory[i]).collect()
}

/// Moves `item` next to `anchor`; `false` if there is nothing to move.
pub fn move_next_to<T: Copy + PartialEq>(list: &mut Vec<T>, item: T, anchor: T, after: bool) -> bool {
    if item == anchor || !list.contains(&anchor) {
        return false;
    }
    let Some(from) = list.iter().position(|&t| t == item) else { return false };
    list.remove(from);
    let to = list.iter().position(|&t| t == anchor).unwrap_or(0) + usize::from(after);
    list.insert(to, item);
    to != from
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [&str; 4] = ["a", "b", "c", "d"];

    fn list(a: &Arrangement) -> Vec<&'static str> {
        a.visible(&ALL, |t| t)
    }

    #[test]
    fn untouched_is_the_factory_order() {
        assert_eq!(list(&Arrangement::default()), ALL);
    }

    #[test]
    fn moving_hiding_and_going_back() {
        let mut a = Arrangement::default();
        a.move_next_to(&ALL, |t| t, "d", "a", false);
        assert_eq!(list(&a), ["d", "a", "b", "c"]);
        a.toggle("a");
        assert_eq!(list(&a), ["d", "b", "c"]);
        a.toggle("a");
        assert_eq!(list(&a), ["d", "a", "b", "c"], "it goes back to its place");
        a.move_next_to(&ALL, |t| t, "d", "c", true);
        assert!(a.is_empty(), "as by default, nothing is saved");
    }

    #[test]
    fn unknown_and_new_things() {
        let a = Arrangement { order: vec!["c".into(), "old".into(), "a".into(), "c".into()], hidden: vec!["old".into()] };
        assert_eq!(list(&a), ["c", "d", "a", "b"], "what is missing goes after its neighbor");
    }

    #[test]
    fn lists_that_share_the_order_do_not_step_on_each_other() {
        let other = ["x", "y"];
        let mut a = Arrangement::default();
        a.move_next_to(&other, |t| t, "y", "x", false);
        a.move_next_to(&ALL, |t| t, "b", "a", false);
        a.move_next_to(&ALL, |t| t, "b", "a", true);
        assert_eq!(a.visible(&other, |t| t), ["y", "x"]);
        assert_eq!(list(&a), ALL);
    }
}
