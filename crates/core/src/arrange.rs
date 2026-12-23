//! El orden que da el usuario a las cosas de una lista (pestañas, filas,
//! botones) y cuáles esconde. Se guardan nombres, no posiciones: así una
//! versión nueva puede añadir cosas, y lo que ya no exista se ignora.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Arrangement {
    /// Los nombres, en orden. Lo que falte va detrás de lo que tiene delante de fábrica.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    /// Los que no se ven.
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

    /// `factory` (en su orden de fábrica) en el orden elegido, con lo escondido incluido.
    pub fn sorted<T: Copy>(&self, factory: &[T], id: impl Fn(T) -> &'static str) -> Vec<T> {
        sorted(&self.order, factory, id)
    }

    /// Lo mismo, sin lo escondido.
    pub fn visible<T: Copy>(&self, factory: &[T], id: impl Fn(T) -> &'static str) -> Vec<T> {
        let mut out = self.sorted(factory, &id);
        out.retain(|&t| self.shows(id(t)));
        out
    }

    /// Lleva `item` al lado de `anchor`. `factory` es la lista entera, con lo
    /// que ahora no se ve por no estar instalado: así también guarda su sitio.
    pub fn move_next_to<T: Copy + PartialEq>(&mut self, factory: &[T], id: impl Fn(T) -> &'static str, item: T, anchor: T, after: bool) {
        let mut list = self.sorted(factory, &id);
        if !move_next_to(&mut list, item, anchor, after) {
            return;
        }
        // Varias listas (las filas de cada pestaña) comparten `order`.
        self.order.retain(|o| !factory.iter().any(|&t| id(t) == o));
        if list != factory {
            self.order.extend(list.into_iter().map(|t| id(t).to_string()));
        }
    }
}

/// `factory` según `order`; lo que `order` no nombra va detrás de su vecino de fábrica.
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

/// Mueve `item` al lado de `anchor`; `false` si no hay nada que mover.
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
        assert_eq!(list(&a), ["d", "a", "b", "c"], "vuelve a su sitio");
        a.move_next_to(&ALL, |t| t, "d", "c", true);
        assert!(a.is_empty(), "como de fábrica, no se guarda nada");
    }

    #[test]
    fn unknown_and_new_things() {
        let a = Arrangement { order: vec!["c".into(), "vieja".into(), "a".into(), "c".into()], hidden: vec!["vieja".into()] };
        assert_eq!(list(&a), ["c", "d", "a", "b"], "lo que falta va detrás de su vecino");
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
