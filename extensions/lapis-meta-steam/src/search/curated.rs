//! The tags the player is offered to browse by, as SteamDB groups them. Names come from
//! Steam at run time; only the ids and their order are chosen here.

pub(crate) struct Group {
    pub id: &'static str,
    pub title: &'static str,
    pub kind: &'static str,
    pub tag_ids: &'static [u32],
}

pub(crate) const GROUPS: [Group; 2] = [
    Group {
        id: "themes-moods",
        title: "Themes & Moods",
        kind: "mood",
        tag_ids: &[
            4166,   // Atmospheric
            1684,   // Fantasy
            1654,   // Relaxing
            4136,   // Funny
            1667,   // Horror
            3942,   // Sci-fi
            5350,   // Family Friendly
            4004,   // Retro
            4342,   // Dark
            5716,   // Mystery
            1719,   // Comedy
            1721,   // Psychological Horror
            97376,  // Cozy
            552282, // Wholesome
        ],
    },
    Group {
        id: "genres",
        title: "Genres",
        kind: "genre",
        tag_ids: &[
            19,   // Action
            21,   // Adventure
            122,  // RPG
            9,    // Strategy
            599,  // Simulation
            597,  // Casual
            1664, // Puzzle
            1625, // Platformer
            699,  // Racing
            701,  // Sports
            1774, // Shooter
            1662, // Survival
            1716, // Roguelike
            492,  // Indie
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_id_has_its_name_in_the_captured_popular_tags() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/steam/search/populartags.json"
        );
        let tags: Vec<serde_json::Value> =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let name = |id: u32| {
            let tag = tags.iter().find(|t| t["tagid"] == id);
            tag.map(|t| t["name"].as_str().unwrap().to_owned())
        };
        let expected = [
            "Atmospheric",
            "Fantasy",
            "Relaxing",
            "Funny",
            "Horror",
            "Sci-fi",
            "Family Friendly",
            "Retro",
            "Dark",
            "Mystery",
            "Comedy",
            "Psychological Horror",
            "Cozy",
            "Wholesome",
            "Action",
            "Adventure",
            "RPG",
            "Strategy",
            "Simulation",
            "Casual",
            "Puzzle",
            "Platformer",
            "Racing",
            "Sports",
            "Shooter",
            "Survival",
            "Roguelike",
            "Indie",
        ];
        let ids = GROUPS.iter().flat_map(|g| g.tag_ids.iter().copied());
        assert_eq!(ids.clone().count(), expected.len());
        for (id, expected) in ids.zip(expected) {
            assert_eq!(name(id).as_deref(), Some(expected), "{id}");
        }
    }
}
