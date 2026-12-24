//! The orders the Lists tab puts the lists people made in (src/lib/lists/order.ts in the
//! Android repo): as last played or opened, by name, newest made first, by how many songs, by
//! how long they play, and in an order of somebody's own. The rules are the phone's to the
//! letter, and the test holds them to the phone's own ordering of made-up lists
//! (data/lists.json, from scripts/export-phone.mjs).

use std::cmp::Ordering;

use crate::order::{canonical_label, rank_key};

/// An order of the lists (ListOrder), in the order the button steps through them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListOrder {
    Played,
    Name,
    Made,
    Songs,
    Length,
    Manual,
}

/// Every order, as the button steps through them (LIST_ORDERS).
pub const LIST_ORDERS: [ListOrder; 6] =
    [ListOrder::Played, ListOrder::Name, ListOrder::Made, ListOrder::Songs, ListOrder::Length, ListOrder::Manual];

impl ListOrder {
    /// As the phone keeps it in its setting (`lists:order`).
    pub fn key(self) -> &'static str {
        match self {
            ListOrder::Played => "played",
            ListOrder::Name => "name",
            ListOrder::Made => "made",
            ListOrder::Songs => "songs",
            ListOrder::Length => "length",
            ListOrder::Manual => "manual",
        }
    }

    /// The order a setting names; none for one this version does not know, which the setting's
    /// reader takes as its first (choiceSetting).
    pub fn of_key(key: &str) -> Option<ListOrder> {
        LIST_ORDERS.into_iter().find(|order| order.key() == key)
    }

    /// The order a press lands on, round from the last to the first (nextListOrder).
    pub fn next(self) -> ListOrder {
        let at = LIST_ORDERS.iter().position(|&order| order == self).unwrap_or(0);
        LIST_ORDERS[(at + 1) % LIST_ORDERS.len()]
    }

    /// Its sign on the order's button (ORDER_SIGNS), as OrderIcon names it.
    pub fn sign(self) -> &'static str {
        match self {
            ListOrder::Played => "played",
            ListOrder::Name => "name",
            ListOrder::Made => "new",
            ListOrder::Songs => "count",
            ListOrder::Length => "length",
            ListOrder::Manual => "manual",
        }
    }

    /// What a screen reader says the order is (lists.screen.order.spoken), in the language in use.
    pub fn spoken(self) -> String {
        let key = match self {
            ListOrder::Played => "played",
            ListOrder::Name => "name",
            ListOrder::Made => "made",
            ListOrder::Songs => "songs",
            ListOrder::Length => "length",
            ListOrder::Manual => "manual",
        };
        crate::words::tab().spoken.get(key).cloned().unwrap_or_default()
    }
}

/// What orderLists needs of a list.
pub trait Orderable {
    fn id(&self) -> i64;
    fn name(&self) -> &str;
    fn created_at(&self) -> i64;
    /// Its place in an order of somebody's own, none before it was given one.
    fn position(&self) -> Option<i64>;
}

/// Two names as the library orders them (compareNames): without their case, in the alphabet as
/// Turkish reads it.
pub fn compare_names(left: &str, right: &str) -> Ordering {
    rank_key(&canonical_label(left)).cmp(&rank_key(&canonical_label(right)))
}

/// [lists] in [order] (orderLists). [songs] and [seconds] say how many songs a list holds and
/// how long it plays, as the tab counts them against the library; a length not known (None)
/// goes after every one that is. Ties go by name, then by id. Played is the order the lists
/// came in, already that one. In an order of somebody's own, a list given no place yet comes
/// after those that have one, as it came.
pub fn order_lists<T: Orderable + Clone>(
    lists: &[T],
    order: ListOrder,
    songs: impl Fn(&T) -> i64,
    seconds: impl Fn(&T) -> Option<f64>,
) -> Vec<T> {
    let mut out = lists.to_vec();
    let by_name = |a: &T, b: &T| compare_names(a.name(), b.name()).then(a.id().cmp(&b.id()));
    match order {
        ListOrder::Played => {}
        // A stable sort keeps the lists that tie as they came, as the phone's does by its index.
        ListOrder::Manual => out.sort_by_key(|list| list.position().unwrap_or(i64::MAX)),
        ListOrder::Name => out.sort_by(by_name),
        ListOrder::Made => out.sort_by(|a, b| b.created_at().cmp(&a.created_at()).then_with(|| by_name(a, b))),
        ListOrder::Songs => out.sort_by(|a, b| songs(b).cmp(&songs(a)).then_with(|| by_name(a, b))),
        ListOrder::Length => out.sort_by(|a, b| match (seconds(a), seconds(b)) {
            (Some(left), Some(right)) => right.total_cmp(&left).then_with(|| by_name(a, b)),
            (None, None) => by_name(a, b),
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
        }),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Made {
        id: i64,
        name: String,
        created_at: i64,
        position: Option<i64>,
        songs: i64,
        seconds: Option<f64>,
    }

    impl Orderable for Made {
        fn id(&self) -> i64 {
            self.id
        }
        fn name(&self) -> &str {
            &self.name
        }
        fn created_at(&self) -> i64 {
            self.created_at
        }
        fn position(&self) -> Option<i64> {
            self.position
        }
    }

    /// The phone's own order of made-up lists in each of its orders, and the order after each
    /// (data/lists.json): Turkish names, case, a dotted capital I, spaces round a name, ties.
    #[test]
    fn orders_the_lists_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../../data/lists.json")).unwrap();
        let lists: Vec<Made> = data["lists"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| Made {
                id: l["id"].as_i64().unwrap(),
                name: l["name"].as_str().unwrap().into(),
                created_at: l["createdAt"].as_i64().unwrap(),
                position: l["position"].as_i64(),
                songs: l["songs"].as_i64().unwrap(),
                seconds: l["seconds"].as_f64(),
            })
            .collect();
        for order in LIST_ORDERS {
            let ids: Vec<i64> = order_lists(&lists, order, |l| l.songs, |l| l.seconds).iter().map(|l| l.id).collect();
            let phone: Vec<i64> = data["orders"][order.key()].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
            assert_eq!(ids, phone, "{}", order.key());
            assert_eq!(order.next().key(), data["next"][order.key()].as_str().unwrap());
            assert_eq!(ListOrder::of_key(order.key()), Some(order));
        }
        assert_eq!(ListOrder::of_key("loudest"), None);
    }
}
