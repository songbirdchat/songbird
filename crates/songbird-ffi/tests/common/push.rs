//! The push service, with a stand-in where Apple would be: which phones it woke, and that it
//! never said more than the constant wake-up.
#![allow(dead_code, reason = "each test uses some of it")]

use std::io::{BufRead as _, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{Servers, binary, env, random_hex_of};

pub struct PushService {
    child: Child,
    /// The token of every push so far.
    sent: Arc<Mutex<Vec<String>>>,
}

impl Drop for PushService {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl PushService {
    /// Starts it on the queue of `stack`. It knows no phone's own registration, so it counts
    /// the wake-ups of private groups alone, which carry their address.
    pub async fn start(stack: &Servers) -> Option<Self> {
        Self::on(stack, &format!("{}_unregistered", stack.database)).await
    }

    /// The same, with the registrations the api keeps: messages between two people wake too.
    pub async fn start_registered(stack: &Servers) -> Option<Self> {
        Self::on(stack, &format!("{}_push", stack.database)).await
    }

    async fn on(stack: &Servers, database: &str) -> Option<Self> {
        let bin = binary("SONGBIRD_TEST_PUSH_BIN", "examples/push_stand_in")?;
        let file = |name: &str| {
            let path = stack.config_dir.path().join(format!("{name}.hex"));
            std::fs::read_to_string(path).unwrap()
        };
        let mut child = Command::new(bin)
            .env("SB_STAND_IN_VALKEY", env("SONGBIRD_TEST_VALKEY_JOBS")?)
            .env("SB_STAND_IN_JOBS", file("jobs"))
            .env("SB_STAND_IN_INDEX", file("push-index"))
            .env("SB_STAND_IN_PUSH_KEY", random_hex_of(&stack.push_private))
            .env("SB_STAND_IN_SURREAL", env("SONGBIRD_TEST_SURREALDB")?)
            .env(
                "SB_STAND_IN_USER",
                env("SONGBIRD_TEST_SURREALDB_USER").unwrap_or_else(|| "root".into()),
            )
            .env("SB_STAND_IN_PASS", env("SONGBIRD_TEST_SURREALDB_PASS")?)
            .env("SB_STAND_IN_DATABASE", database)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let (ready, is_ready) = tokio::sync::oneshot::channel();
        let kept = Arc::clone(&sent);
        std::thread::spawn(move || {
            let mut ready = Some(ready);
            for line in lines.map_while(Result::ok) {
                if let Some(ready) = ready.take() {
                    assert_eq!(line, "ready");
                    let _ = ready.send(());
                    continue;
                }
                let (token, what) = line.split_once(' ').unwrap();
                // Kept as a push to nobody known, which fails the test that waits for it.
                let token = if what == "constant" { token } else { what };
                kept.lock().unwrap().push(token.to_owned());
            }
        });
        let service = Self { child, sent };
        tokio::time::timeout(Duration::from_secs(60), is_ready)
            .await
            .expect("the push service starts")
            .expect("the push service runs");
        Some(service)
    }

    /// How many pushes this token got so far.
    pub fn count(&self, token: [u8; 32]) -> usize {
        let token = random_hex_of(&token);
        let sent = self.sent.lock().unwrap();
        assert!(!sent.iter().any(|t| t == "other"), "a push said something");
        sent.iter().filter(|t| **t == token).count()
    }

    /// Waits until `token` got more than `before`.
    pub async fn wakes(&self, token: [u8; 32], before: usize, secs: u64) {
        tokio::time::timeout(Duration::from_secs(secs), async {
            while self.count(token) <= before {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the phone is woken");
    }

    /// Waits until nothing was sent to anyone for a while: a burst's last push is out.
    pub async fn settles(&self) {
        let all = || self.sent.lock().unwrap().len();
        let mut before = all();
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if all() == before {
                return;
            }
            before = all();
        }
    }
}
