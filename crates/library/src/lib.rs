//! 曲の一覧。曲のフォルダを上流 DTXManiaNX と同じ決まりで探し、BOX と曲の木にする。
//!
//! [`setdef`] は set.def の読み方、[`scan`] はフォルダの探し方、[`sort`] は選曲の並べ替え、[`search`] は検索、
//! [`import`] はドロップされた zip やフォルダを曲のフォルダへ写す。[`cache`] は前に読んだ譜面の頭の覚え。

pub mod cache;
pub mod import;
pub mod scan;
pub mod search;
pub mod setdef;
pub mod sort;

pub use cache::HeadCache;
pub use scan::{ChartHead, Library, Node, Progress, Song, SongBox, SongChart, scan, scan_with};
pub use setdef::{DEFAULT_LABELS, LEVELS, SetDefBlock, parse_set_def};
pub use sort::{ChartStats, SortKind, Stats};
