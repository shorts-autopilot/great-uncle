//! Desktop model, kept apart from the window so it can be tested headless.
//!
//! The model owns no show state and no lighting maths. It turns a click or a
//! key into the same command text the terminal would receive and hands it to
//! `App::execute`. The window is a drawing of `openlight_app::Snapshot` plus
//! this model.

pub mod encoder;
pub mod input;
pub mod model;
pub mod patch;
pub mod pools;
pub mod view3d;
pub mod workspace;

pub use encoder::{EncoderParameter, EncoderTab, ENCODER_COUNT};
pub use model::{CommandHistory, Model};
pub use pools::Pool;
pub use workspace::{GridRect, Window, WindowId, WindowKind, WindowTab, Workspace, COLUMNS, ROWS};
