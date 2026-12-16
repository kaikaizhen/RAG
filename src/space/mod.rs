//! 空間（Space）：知識庫、聊天與筆記都屬於某個空間，授權一律由伺服器依成員資格判斷。

pub mod context;
pub mod management;
pub mod resolver;
pub mod roles;
pub mod scope;

pub use context::{SpaceExecution, SpaceRejection};
pub use management::SpaceManagement;
pub use resolver::{SpaceContext, SpaceResolutionFailure, resolve};
