# Playing Cross-fight

Choose any two different games in either order. The roster includes Tekken 3,
Tekken Tag Tournament, Tekken 4, Virtua Fighter 4 Evolution, Dead or Alive 2 Hardcore,
Bloody Roar, Bloody Roar 2, Bloody Roar 3, Tobal 2, Soulcalibur II, Mortal Kombat: Deception, Last Bronx, Ehrgeiz, Garouden Breakblow, Tekken 5, KOF: Maximum Impact 2, Street Fighter EX3, Rival Schools, Battle Arena Toshinden 2, Zero Divide, Dragon Ball Z: Budokai 3, Bushido Blade 2, Dead or Alive 3 and Tao Feng: Fist of the Lotus. The four imported Bloody Roar fighters need both PS1 packs.
Cross-fight converts both PS1 games at 256 native units per metre for models,
movement and hit detection. Existing conversions work without reimporting.
The [fighter height reference](fighter-heights.md) compares published
profiles with measured poses for the games it covers and marks gaps in the sources.

In **Game data**, choose **Cross-fight** and add the discs of the fighters’ games and the arena.
**Game data → Unlock All Characters** defaults to **On** for every game.
Turn it off to use each game's existing progression rules where available.
[Soulcalibur II](crossover.md#soulcalibur-ii) adds 24 roster slots and 41 arena records. Astaroth and Berserker can use low throws against a crouching opponent.
Tobal 2 adds up to 200 fighters and 15 battle arenas to [Cross-fight](crossover.md#tobal-2).
With Tekken 3, [Tekken](crossover.md#arenas-that-join-tekken-3) adds its 11 arenas and Tekken 2 adds its 23 with its fighters.
[Mortal Kombat: Deception](crossover.md#mortal-kombat-deception) adds 24 fighters with two outfits each and 22 arenas from the US PS2 disc.
[Last Bronx](crossover.md#last-bronx) adds nine fighters with their outfits and nine arenas from the US Saturn disc.
[Ehrgeiz](crossover.md#ehrgeiz) adds sixteen fighters with two costumes each and eleven arenas from the US PlayStation disc.
[Garouden Breakblow](crossover.md#garouden-breakblow) adds 41 fighters with their costumes and 24 arenas from the Japanese PS2 disc.
[Tekken 5](crossover.md#tekken-5) adds 33 fighters with their costumes and 17 arenas from the US PS2 disc.
[KOF: Maximum Impact 2](crossover.md#kof-maximum-impact-2) adds 38 fighters with two costumes each and 33 arenas from the US PS2 disc.
[Street Fighter EX3](crossover.md#street-fighter-ex3) adds 25 fighters with their costumes and 13 arenas from the US PS2 disc.
[Rival Schools](crossover.md#rival-schools) adds 20 fighters with their costumes and 12 arenas from the US PlayStation disc.
[Battle Arena Toshinden 2](crossover.md#battle-arena-toshinden-2) adds 15 fighters with four costumes each and 16 arenas from the US PlayStation disc.
[Zero Divide](crossover.md#zero-divide) adds 11 robots in two colours each and ten arenas from the US PlayStation disc.
[Dragon Ball Z: Budokai 3](crossover.md#dragon-ball-z-budokai-3) adds 47 fighters with 112 costumes and 16 arenas from the European PlayStation 2 disc.
[Bushido Blade 2](crossover.md#bushido-blade-2) adds 28 fighters with 224 choices of outfit and weapon and 32 arenas from the American PlayStation disc.
[Dead or Alive 3](crossover.md#dead-or-alive-3) adds 18 fighters with 68 costumes and 26 arenas from the American Xbox disc.
[Tao Feng: Fist of the Lotus](crossover.md#tao-feng) adds 13 fighters with two costumes each and 13 arenas from the European Xbox disc.
Choose **Cross-fight** on the Game data screen. Two to four local players can browse fighters
and outfits at the same time. Press **Start** on an extra controller during fighter select to join.
Choose fighters from at least two games, with a different outfit for each copy of the same fighter.
Press **A** to get ready. Once everyone is ready, browse the arenas in 3D.
Press **A** on an arena to fight immediately. After the final result, the picker reopens with
everyone’s last fighter selected and unlocked.

With three or four fighters, play a free-for-all. Four players can also choose **2 vs 2**
(P1 and P3 against P2 and P4). Each player has a separate life bar and keeps their controller
throughout the match. **Menu** has independent switches for selection music, sound effects
and visual effects. On desktop, `openkumite --cross-fight-menu` opens the picker directly.
See [controls and local match rules](crossover.md#local-play).
The training menu can show the [hit volumes](crossover.md#seeing-the-hit-volumes).
For [two-player rollback](crossover.md#two-player-netplay), select **Online** on the arena
screen on both devices. Enter the same Matchbox server and room code, then host as P1 or join as P2.

Thirteen Cross-fight games can initiate and receive standing throws. Tobal 2 fighters can only receive them. During a throw or hold,
the attacker's game directs the action and camera. Between throws, VF4 Evolution's
camera follows both fighters. On uneven ground, foot IK bends each supporting
leg and tilts the foot to match the surface. [See how it works](crossover.md#throws-cameras-and-foot-placement).

Kasumi versus Jenny on a DOA2 arena needs only DOA2 and BR3. With BR3 installed,
two-player Cross-fight uses its life bars, timer and round markers. The optional
Tekken 3 pack supplies the announcer and round calls. Without BR3, Cross-fight uses
the Tekken 3 bars when available or the built-in HUD.
The commands below play `crossfight.pak`, a pak made with the games they name.

**Watch Jenny fight Ayane on Dural’s Stage**

Convert BR3, DOA2 and VF4 Evolution. The tunnel moves as the fighters gain or lose the life lead.

```sh
openkumite crossfight.pak \
  --player br3:jenny --opponent doa2:ayane --stage vf4:DUR --ai 1,2
```

**Play as Kasumi against CPU Jenny on the DOA2 sunset rig**

```sh
openkumite crossfight.pak \
  --player doa2:kasumi --opponent br3:jenny --stage doa2:stage38 --ai 2
```

Move with WASD. Use U to guard, I to punch, O to kick and U + I to throw.
Use `--ai 1` to play as Jenny with the player 2 controls below, or `--ai 1,2` to watch both CPUs.

**Play as Bakuryu against CPU Yoshimitsu on the DOA2 night rig**

```sh
openkumite crossfight.pak \
  --player ttt:yoshimitsu --opponent br3:bakuryu --stage doa2:stage44 --ai 1
```

Stage 44 has spinning machinery, lightning and a shallow pool that ripples and splashes as fighters move.
The deck slopes up to a 54-panel railing. Use `--stage doa2:stage38` to fight there at sunset
or `--stage doa2:stage36` for the octagonal cage. BR3 matches default to the night rig when available.

The rig skies follow the two cloud layers measured in the original PS2 game (SLUS-20071).
At 60 Hz they loop every 12 and 4 seconds at sunset and every 24 and 8 seconds at night.
During a crossover KO replay, the rig machinery, sky, lightning and water rewind with the fighters.
The cage’s front board shows the matchup. All three boards scroll the same welcome message.
They use the engine font because the current DOA2 export omits the original letter meshes.
The other board messages and breakable cage sides are still missing.

| Bloody Roar 3 (player 2) | Keyboard |
|---|---|
| Walk | Left or Right |
| Sidestep | Up |
| Guard or crouch guard | J or Down + J |
| Punch or kick | K or L |
| Advancing or crouching attack | Hold Toward or Down and press K or L |
| Transform when the Beast prompt appears | H or K + L together |
| Hyper Beast at full charge | H + J or K + L + J |
| Pause, rematch or quit | Space, Enter or Escape |

Use `--ai 2` to control Yoshimitsu, or omit `--ai 1` for two local players. Player 1 uses WASD to move
and U, I, O and P for Tekken buttons 1 through 4.

To record a 360p exhibition, replace `--ai 1` in the example with
`--ai 1,2 --rounds 1 --frames 5700 --size 640x360 --video fight.mp4`.
The recording includes both entrances, the slow-motion replay and the winner’s full pose.
For Paul against Yugo on the same stage, use `--player ttt:paul --opponent br3:yugo`.

All 14 BR3 fighters use entrance and victory animations from the converted disc.
Round wins and match wins use different poses. When Yugo wins the match in Beast form,
he returns to human form during his spin. Use `--no-intros` to skip the entrances.

Bakuryu starts ready to transform. The lower-right gauge shows the **second** charge in
yellow, so an empty strip with **BEAST CHANGE!!** is ready. Watch for the animated Beast
button after the message fades. At full charge the strip flashes white.

Normal Beast form lasts until a knockdown or throw breaks a depleted gauge. Taking hits
costs energy. After reverting, build the blue charge by fighting and guarding. Hyper Beast
hides the gauge and runs on a timer. Once spent, it locks transformation for the rest of the match.

In crossover, **H** requests Beast change. Both players can move while the change
plays, and the burst can hit a nearby opponent. In Beast form, **H** sends the Beast
attack button. The BR3 fighter uses the command, animation, hit volume and energy
scripts from your converted disc. With `--ai 2`, the fighter's CPU runs those same
moves. CPU Yoshimitsu picks from 17 openers, dashes into range and branches into
punch and kick strings. He can switch to a low kick against standing guard or
stop a string when an opponent counters. His inputs use Tekken Tag’s normal
timing, recovery and damage.

Choose any of the 14 BR3 fighters and three costumes. For example,
`--opponent br3:BAK:2` selects Bakuryu's second costume. A crossover runs at 60 Hz
and keeps the disc's BR3 timing, including 50 Hz on the European version.
Bakuryu’s Beast Drive carries a hit through the spin, the finishing blow and the
opponent’s landing. For a standing throw at close range, press guard and punch
together in BR3 or punch and kick together in the two PS1 Bloody Roar games.

See the [crossover guide](crossover.md) for pack paths, other matchups and mode limitations.
