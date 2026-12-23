# ok_crossfight_pak_builder

Makes Cross-fight's game pak for [OpenKumite](https://github.com/openkumite/openkumite) from your own discs: fighters of different games against each other.

[Download `crossfight.builder`](https://github.com/openkumite/ok_crossfight_pak_builder/releases/latest) and add it in OpenKumite (GAME DATA, GAME PAKS, ADD A PAK OR BUILDER), then choose your disc. Or make the pak from source:

```sh
sh build_logic.sh
cargo run --release -- crossfight crossfight.pak --t3 "/path/to/Tekken 3.cue" --vf4 "/path/to/Virtua Fighter 4 Evolution.iso"
```

It takes any two games or more; without arguments it lists them all. The pak holds everything it needs and uses no other pak.
Open it with `openkumite crossfight.pak`, or add it in the launcher. It holds data from your discs: keep it for your own use.

- `docs/`: [how to play](docs/playing.md) and how the logic is built
- `game/`: the logic (how fighters of two games meet, the picker, the picture). Each game's own rules come from its pak builder
- `build_logic.sh`: builds the logic as WASM into `logic/` (not in git), which goes into the pak
- `src/`: the pak builder. The games' converters read the discs

`sh check.sh` runs every check. Tests marked as ignored need the games' converted data (`OPENKUMITE_ASSETS`, `OK_CROSSOVER_ROOT`).
Those in `tests/` play a pak in the real program: `OPENKUMITE` names the program, `OK_XF_PAK` the pak.
