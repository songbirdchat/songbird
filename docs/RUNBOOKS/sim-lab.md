# The simulator's lab

The lab queues campaigns of the [simulator](../simulation/README.md), keeps the failures, makes them
smaller and shows what may be published. It runs on an engineer's machine and is no part of the
website or of a deployment.

```sh
cargo xtask sim lab                       # prints an address with a key for this start
cargo xtask sim lab --port 4730 --jobs 2 --dir target/sim-lab
```

It listens on the loopback interface only and refuses another `--bind`. The key is new at every
start and is needed for every request; a request that changes something must come from the lab's own
page. It has no field for a target, a command or an address: the only thing it can start is the
simulator. To use it from elsewhere, forward the port over SSH.

## Work

- **Queue a campaign** with a first seed, a number of seeds and a length. It runs in parts of 100.
  Pausing or stopping takes effect after the part in hand. Emergency stop does that for everything.
- **A failure** can be made smaller, played beside a run that passes, and copied as a command.
- **Export** shows exactly the fields that would leave the machine. It writes a file; publishing is a
  commit that someone reviews.

## Data

`target/sim-lab/lab.json` is replaced as a whole after each step, and `audit.log` has a line for
each action. After a crash a part that was under way runs again; after three tries it is given up
and named. The newest 60 jobs are kept. Deleting the folder while the lab is off loses only
these results.

| Symptom | Do |
| --- | --- |
| "is of a later version" | The file was written by a newer lab. Use that one, or another `--dir` |
| "address in use" | Another lab is running. Use it, or another `--port` |
| 401 after a restart | Open the address printed by the new start |
