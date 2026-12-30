# ok_crossfight_pak_builder

Makes Cross-fight's game pak for [OpenKumite](https://github.com/openkumite/openkumite) from your own discs: fighters of different games against each other.

[Download `crossfight.builder`](https://github.com/openkumite/ok_crossfight_pak_builder/releases/latest) and add it in OpenKumite (GAME DATA, GAME PAKS, ADD A PAK OR BUILDER), then choose your disc. Or make the pak from source:

```sh
sh build_logic.sh
cargo run --release -- crossfight crossfight.pak --t3 "/path/to/Tekken 3.cue" --vf4 "/path/to/Virtua Fighter 4 Evolution.iso"
```

The source build also accepts [Mortal Kombat: Deception (USA)](docs/crossover.md#mortal-kombat-deception) with `--mkd`, [Last Bronx (USA)](docs/crossover.md#last-bronx) with `--lastbronx`, [Ehrgeiz (USA)](docs/crossover.md#ehrgeiz) with `--ehrgeiz`, [Garouden Breakblow (Japan)](docs/crossover.md#garouden-breakblow) with `--garouden`, [Tekken 5 (USA)](docs/crossover.md#tekken-5) with `--t5`, [KOF: Maximum Impact 2 (USA)](docs/crossover.md#kof-maximum-impact-2) with `--kofmi2`, [Street Fighter EX3 (USA)](docs/crossover.md#street-fighter-ex3) with `--sfex3`, [Rival Schools (USA)](docs/crossover.md#rival-schools) with `--rivalschools`, [Battle Arena Toshinden 2 (USA)](docs/crossover.md#battle-arena-toshinden-2) with `--toshinden2`, [Zero Divide (USA)](docs/crossover.md#zero-divide) with `--zerodivide`, [Dragon Ball Z: Budokai 3 (Europe)](docs/crossover.md#dragon-ball-z-budokai-3) with `--budokai3`, [Bushido Blade 2 (USA)](docs/crossover.md#bushido-blade-2) with `--bushidoblade2`, [Dead or Alive 3 (USA)](docs/crossover.md#dead-or-alive-3) with `--doa3` and [Tao Feng (Europe)](docs/crossover.md#tao-feng) with `--taofeng`. Pair any with a second game, for example Tekken 4.

With Tekken 3 (`--t3`) go [the arenas of the first two Tekken games and Counter-Strike](docs/crossover.md#arenas-that-join-tekken-3): `--t1`, `--t2` and `--cs`.

It takes any two games or more. Run the builder without arguments to list them. The pak holds everything it needs and uses no other pak.
Open it with `openkumite crossfight.pak`, or add it in the launcher. It holds data from your discs: keep it for your own use.

- `docs/`: [how to play](docs/playing.md) and how the logic is built
- `game/`: the logic (how fighters of two games meet, the picker, the picture). The controllers use each game's pak builder or an adapter for Cross-fight
- `build_logic.sh`: builds the logic as WASM into `logic/` (not in git), which goes into the pak
- `src/`: the pak builder. The games' converters read the discs

`sh check.sh` runs every check. Tests marked as ignored need the games' converted data (`OPENKUMITE_ASSETS`, `OK_CROSSOVER_ROOT`).
Those in `tests/` play a pak in the real program: `OPENKUMITE` names the program, `OK_XF_PAK` the pak.
