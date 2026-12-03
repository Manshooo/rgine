//! Project creation shared by the command line and launcher.

mod new_project;

pub use new_project::{PROJECT_TEMPLATES, create_project};

pub mod projects;

/// Read a destination directory as one line so paths can contain spaces.
pub fn prompt_directory() -> std::io::Result<std::path::PathBuf> {
    use std::io::{self, Write};
    let mut line = String::new();
    loop {
        eprint!("Project directory: ");
        io::stderr().flush()?;
        line.clear();
        if io::stdin().read_line(&mut line)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Project creation cancelled",
            ));
        }
        let path = line.trim_end_matches(['\r', '\n']);
        if !path.trim().is_empty() {
            return Ok(path.into());
        }
    }
}
