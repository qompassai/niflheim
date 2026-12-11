# Cargo.lock — the pinned world

`Cargo.toml` declares *requirements* (`bevy = "0.20"` means "any
0.20.x the resolver likes"). `Cargo.lock` records the *resolution*:
the exact 562 packages, with versions and checksums, that this tree
was last built and tested against. In this tree it is lockfile
version 4 and it is **committed to git**.

## Why a game commits its lockfile

The library/application distinction decides this. A library leaves its
lockfile uncommitted so downstream users resolve fresh; an application
— anything whose built artefact is the product — commits it, because
"the game changed behaviour" must never be traceable to "a dependency
silently moved on Tuesday." Niflheim is an application. The lockfile
is also a security surface: the checksums in it are the difference
between "the crates.io package we audited" and "whatever the network
served today," which is why the Nix package builds elsewhere in the
estate vendor against this file rather than re-resolving.

## Reading the number: 562

Five hundred sixty-two packages for a manifest that names three
dependencies is not bloat in the pejorative sense; it is the transitive
truth of a game engine — windowing, GPU abstraction, ECS, text
shaping, image codecs, platform glue for four operating systems. The
decision-relevant facts are:

- The count is a *cost you can watch*. A dependency change that moves
  it by hundreds deserves the same scrutiny as one that moves it by
  one; both are visible in the lockfile diff, which is exactly why the
  file is committed and reviewed.
- Most of those packages are platform-gated in the graph (Windows,
  macOS, Wasm system crates sit in the lock but never compile on
  Linux). The lock is the *union* over targets; any single build
  compiles a subset.

## Update discipline

`cargo update` is a deliberate act, never a reflex: update, read the
diff as a changelog of your supply chain, run the full gate battery,
commit the lock with the change that required it. Updating "to stay
current" without a reason converts a pinned world into a rolling one
and throws away the property the file exists to provide. The flake
([next chapter](flake.md)) freezes the *tools*; the lockfile freezes
the *code*. Neither substitutes for the other.
