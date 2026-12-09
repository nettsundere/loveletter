//! The services that loveletter asks of the operating system. Each module
//! does one job, with a Unix body and a Windows body that the build chooses:
//!
//! - [`tree`] starts a command so that one call stops the command and
//!   everything that it started;
//! - [`stop_request`] hears when the person, the terminal or the system asks
//!   loveletter to stop, and asks another program to stop;
//! - [`shell`] runs a command line through the platform's own shell;
//! - [`font_service`] asks the platform's font service which installed
//!   faces have a name. Only Windows needs a body here;
//! - [`window`] starts a console program without a console window of its
//!   own. Only Windows has such a window.
//!
//! The code that uses these modules is the same on every platform. This is
//! a platform crate: the Windows bodies call the Windows API, which only
//! unsafe code can reach.

pub mod font_service;
pub mod shell;
pub mod stop_request;
pub mod tree;
pub mod window;
