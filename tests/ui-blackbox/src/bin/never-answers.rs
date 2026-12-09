//! A stand-in for the loveletter command that never answers, as a reader
//! that hangs does: it takes any arguments and waits ten minutes. A
//! scenario names it in `LOVELETTER_CLI` to prove that Cancel ends a
//! command that the app runs. It is a program of its own so that it runs on
//! every system the scenarios run on; Windows runs no shell script as a
//! program.

fn main() {
    std::thread::sleep(std::time::Duration::from_secs(600));
}
