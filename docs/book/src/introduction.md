# Introduction

Niflheim is a game that teaches Rust by making the player write Rust.
This book is its mirror: it teaches the game's own construction the same
way the game teaches the language — decision by decision, with the
reasoning left in.

**The doorway version.** A Rust project is a handful of small text files
that argue with each other if you let them: `Cargo.toml` says what the
crate *is*, `Cargo.lock` says exactly which versions of everything it
*uses*, `rust-toolchain.toml` says which compiler is allowed to judge
it, `.cargo/config.toml` whispers special instructions for foreign
targets, and a Nix flake can freeze the whole workshop — compiler,
linkers, libraries — into one reproducible room. The `src/` tree is
where the actual game lives. Every chapter here takes one of those
surfaces and asks the same five questions:

1. What decision does this surface carry?
2. What were the alternatives?
3. What does each alternative cost?
4. What did this tree choose, and why?
5. What evidence would change the choice?

**How this book was made.** Every claim in it was checked against the
tree as it stands (branch `pax/teaching-update-t2-20261207`, tip
`23c0c56`), not against the design documents' intentions. Where the
tree and the design disagree — and they do, in named places — the book
says so. A tutorial that describes the project you *meant* to build is
fiction; this one describes the project that exists.

**Order.** The chapters follow dependency order: the manifest that
declares the crate, the lockfile that pins its world, the environment
that builds it, the toolchain and cross-build wiring, then the source
tree from its front door inward, then proof, assets, release, and the
paper record layer. Read it front to back once; after that, the
[decision index](decisions-index.md) is the fast path back to any
single choice.
