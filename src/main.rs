use std::env;
use std::ffi::OsStr;
use std::fs;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

const READ_BUFFER_SIZE: usize = 64 * 1024;
const MAX_WORKERS: usize = 4;
const MIN_FILES_PER_WORKER: usize = 256;

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run() -> io::Result<()> {
    let mut args = env::args_os().skip(1);

    match (args.next(), args.next()) {
        (None, None) => {
            let root = env::current_dir()?;
            let total = count_directory(&root)?;
            println!("{total} total lines in {}", root.display());
            Ok(())
        }
        (Some(path), None) => {
            let path = PathBuf::from(path);
            if path.is_dir() {
                let total = count_directory(&path)?;
                println!("{total} total lines in {}", path.display());
            } else {
                let total = count_file(&path)?;
                println!("{total} lines in {}", path.display());
            }
            Ok(())
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: lines [file-or-directory]",
        )),
    }
}

fn count_directory(path: &Path) -> io::Result<usize> {
    let mut directories = vec![path.to_path_buf()];
    let mut files = Vec::new();

    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let file_type = entry.file_type()?;

            if file_type.is_dir() {
                if should_skip_dir(entry.file_name().as_os_str()) {
                    continue;
                }

                directories.push(entry.path());
                continue;
            }

            if file_type.is_file() {
                files.push(entry.path());
            }
        }
    }

    count_files_in_parallel(files)
}

fn count_file(path: &Path) -> io::Result<usize> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0; READ_BUFFER_SIZE];
    count_lines_in_reader(&mut file, &mut buffer, false)
}

fn count_text_file(path: &Path) -> io::Result<usize> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0; READ_BUFFER_SIZE];
    count_lines_in_reader(&mut file, &mut buffer, true)
}

fn count_files_in_parallel(files: Vec<PathBuf>) -> io::Result<usize> {
    if files.is_empty() {
        return Ok(0);
    }

    let worker_count = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(MAX_WORKERS)
        .min(files.len());

    if files.len() < worker_count * MIN_FILES_PER_WORKER {
        let mut total = 0;
        for path in &files {
            total += count_text_file(path)?;
        }
        return Ok(total);
    }

    if worker_count <= 1 {
        let mut total = 0;
        for path in &files {
            total += count_text_file(path)?;
        }
        return Ok(total);
    }

    let files = Arc::new(files);
    let next_index = Arc::new(AtomicUsize::new(0));
    let mut workers = Vec::with_capacity(worker_count);

    for _ in 0..worker_count {
        let files = Arc::clone(&files);
        let next_index = Arc::clone(&next_index);

        workers.push(thread::spawn(move || -> io::Result<usize> {
            let mut total = 0;
            let mut buffer = vec![0; READ_BUFFER_SIZE];

            loop {
                let index = next_index.fetch_add(1, Ordering::Relaxed);
                let Some(path) = files.get(index) else {
                    break;
                };

                total += count_lines_in_path(path, &mut buffer, true)?;
            }

            Ok(total)
        }));
    }

    let mut total = 0;

    for worker in workers {
        total += worker
            .join()
            .map_err(|_| io::Error::other("line-count worker panicked"))??;
    }

    Ok(total)
}

fn count_lines_in_path(path: &Path, buffer: &mut [u8], reject_nul: bool) -> io::Result<usize> {
    let mut file = File::open(path)?;
    count_lines_in_reader(&mut file, buffer, reject_nul)
}

fn count_lines_in_reader(
    reader: &mut impl Read,
    buffer: &mut [u8],
    reject_nul: bool,
) -> io::Result<usize> {
    let mut newline_count = 0;
    let mut last_byte = 0;
    let mut saw_any_bytes = false;

    loop {
        let bytes_read = reader.read(buffer)?;
        if bytes_read == 0 {
            break;
        }

        saw_any_bytes = true;
        let chunk = &buffer[..bytes_read];

        for &byte in chunk {
            if reject_nul && byte == 0 {
                return Ok(0);
            }

            newline_count += usize::from(byte == b'\n');
        }

        last_byte = chunk[bytes_read - 1];
    }

    if !saw_any_bytes {
        return Ok(0);
    }

    if last_byte == b'\n' {
        Ok(newline_count)
    } else {
        Ok(newline_count + 1)
    }
}

fn should_skip_dir(name: &OsStr) -> bool {
    name == OsStr::new(".git") || name == OsStr::new("target")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::{Cursor, Write};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn counts_lines_with_and_without_trailing_newline() {
        let mut buffer = [0; 8];

        let mut trailing = Cursor::new(b"one\ntwo\n".as_slice());
        assert_eq!(
            count_lines_in_reader(&mut trailing, &mut buffer, false).unwrap(),
            2
        );

        let mut no_trailing = Cursor::new(b"one\ntwo".as_slice());
        assert_eq!(
            count_lines_in_reader(&mut no_trailing, &mut buffer, false).unwrap(),
            2
        );
    }

    #[test]
    fn skips_binary_files_when_requested() {
        let mut buffer = [0; 8];
        let payload = b"text\0still-binary\n";

        let mut binary_checked = Cursor::new(payload.as_slice());
        assert_eq!(
            count_lines_in_reader(&mut binary_checked, &mut buffer, true).unwrap(),
            0
        );

        let mut raw_count = Cursor::new(payload.as_slice());
        assert_eq!(
            count_lines_in_reader(&mut raw_count, &mut buffer, false).unwrap(),
            1
        );
    }

    #[test]
    fn directory_count_skips_git_and_target_directories() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!("lines-cli-test-{unique}"));
        let src_dir = root.join("src");
        let git_dir = root.join(".git");
        let target_dir = root.join("target");

        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&git_dir).unwrap();
        fs::create_dir_all(&target_dir).unwrap();

        write_file(&src_dir.join("main.rs"), "one\ntwo\nthree\n");
        write_file(&git_dir.join("ignored.txt"), "should\nnot\ncount\n");
        write_file(&target_dir.join("build.log"), "also\nignored\n");

        assert_eq!(count_directory(&root).unwrap(), 3);

        fs::remove_dir_all(root).unwrap();
    }

    fn write_file(path: &Path, contents: &str) {
        let mut file = File::create(path).unwrap();
        file.write_all(contents.as_bytes()).unwrap();
    }
}
