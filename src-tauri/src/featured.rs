use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeaturedMagazine {
    pub id: &'static str,
    pub name: &'static str,
    pub tagline: &'static str,
    pub years_hint: &'static str,
}

pub const FEATURED_MAGAZINES: &[FeaturedMagazine] = &[
    FeaturedMagazine {
        id: "byte",
        name: "BYTE Magazine",
        tagline: "The seminal microcomputer & personal computing magazine (1975–1998)",
        years_hint: "1975–1998",
    },
    FeaturedMagazine {
        id: "compute",
        name: "Compute!",
        tagline: "Home computing, BASIC type-in listings, Commodore & Atari coverage",
        years_hint: "1979–1994",
    },
    FeaturedMagazine {
        id: "creative-computing",
        name: "Creative Computing",
        tagline: "David Ahl’s pioneering personal computer & hobbyist magazine",
        years_hint: "1974–1985",
    },
    FeaturedMagazine {
        id: "nintendo-power",
        name: "Nintendo Power",
        tagline: "Classic strategy guides, previews, and 90s gaming culture",
        years_hint: "1988–2012",
    },
    FeaturedMagazine {
        id: "omni",
        name: "OMNI Magazine",
        tagline: "Science fact, futurism, and speculative fiction",
        years_hint: "1978–1995",
    },
    FeaturedMagazine {
        id: "electronic-gaming-monthly",
        name: "Electronic Gaming Monthly",
        tagline: "Multi-platform console reviews and gaming journalism",
        years_hint: "1989–2009",
    },
    FeaturedMagazine {
        id: "dragon",
        name: "Dragon Magazine",
        tagline: "Tabletop RPGs, Dungeons & Dragons lore, and fantasy fiction",
        years_hint: "1976–2007",
    },
    FeaturedMagazine {
        id: "popular-mechanics",
        name: "Popular Mechanics",
        tagline: "Science, technology, automotive, and DIY engineering",
        years_hint: "1902–present",
    },
];
