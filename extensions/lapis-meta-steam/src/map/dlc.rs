//! `dlc`, from the items of the apps the store page lists.

use std::collections::HashSet;

use super::artwork::asset_url;
use super::{given, metadata};
use crate::description::{Dlc, Image, ImageKind};
use crate::steam::store_items::Item;
use crate::text::plain;

const MAX_DLC: usize = 4096;

/// The listed app ids, without repeats.
pub(crate) fn ids(listed: &[u32]) -> Vec<u32> {
    let mut seen = HashSet::new();
    let fresh = listed.iter().copied().filter(|id| seen.insert(*id));
    fresh.take(MAX_DLC).collect()
}

/// One entry for each wanted id that was found and has a name, in the wanted order.
pub(crate) fn build(wanted: &[u32], items: &[Item]) -> Vec<Dlc> {
    let one = |id: &u32| {
        let item = items.iter().find(|i| i.id == *id && i.found())?;
        let name = given(item.name.as_deref()?)?;
        let info = item.basic_info.as_ref();
        let description = info.and_then(|i| i.short_description.as_deref());
        let header = item.assets.as_ref().and_then(|assets| {
            let url = asset_url(assets, assets.header.as_deref())?;
            Some(Image::new(ImageKind::Header, url))
        });
        Some(Dlc {
            canonical_id: format!("steam:{id}"),
            name,
            description: description.map(plain).filter(|t| !t.is_empty()),
            released_on: metadata::released_on(item),
            header,
        })
    };
    wanted.iter().filter_map(one).collect()
}
