#!/usr/bin/env python3
"""Compare the ordered End credits respawn packets against a vanilla 26.3 server."""

import json
import sys

try:
    from . import test_locator_bar_parity as locator
except ImportError:
    import test_locator_bar_parity as locator

NAME = 'server-credits-respawn-parity'
END = 'execute in minecraft:the_end run'
WIN_GAME = 4
LEVEL_CHUNKS_LOAD_START = 13


def cmd(command):
    return f'cmd Alice {command}'


def script(configured):
    setup = [
        'game-events on', 'teleport-bits on', 'events on', 'sounds on',
        cmd('gamerule spawn_monsters false'), cmd('gamerule spawn_mobs false'),
        cmd('setworldspawn 40 -60 0 90 5'),
        cmd('forceload add 0 -32 80 32'),
        cmd(f'{END} forceload add 80 -20 120 40'),
        cmd(f'{END} fill 98 48 3 103 48 34 minecraft:obsidian'),
        cmd(f'{END} fill 100 49 4 101 51 4 minecraft:end_portal'),
    ]
    if configured:
        setup.append(cmd('spawnpoint @s 44 -60 2 -45 -5'))
    return [
        ('setup', setup),
        ('enter-end', [cmd(f'{END} tp @s 100.5 49 0.5 23 10')]),
        ('clear', [cmd(f'{END} kill @e[type=minecraft:ender_dragon]'),
                   cmd('execute in minecraft:overworld run kill @e[type=minecraft:slime]')]),
        ('credits', [cmd(f'{END} tp @s 100.5 50 4.5 23 10')]),
        ('respawn', ['respawn Alice']),
    ]


def shown(lines):
    packets = []
    for line in lines:
        prefix = line.split(' ', 3)
        if len(prefix) != 4 or prefix[0] != 'Alice':
            continue
        _, step, kind, value = prefix
        if kind == 'game-event':
            event = json.loads(value)['event']
            if (step, event) in (('step=credits', WIN_GAME), ('step=respawn', LEVEL_CHUNKS_LOAD_START)):
                packets.append(line)
        elif step == 'step=respawn' and kind in ('respawn', 'teleport-bits', 'event'):
            packets.append(line)
        elif step == 'step=respawn' and kind == 'sound-wire':
            event = json.loads(value)['event']
            if event == 'minecraft:block.portal.travel':
                packets.append(line)
    return packets


def check(packets, _, *, configured):
    expected = [
        ['step=credits', 'game-event'],
        ['step=respawn', 'respawn'],
        ['step=respawn', 'teleport-bits'],
        ['step=respawn', 'game-event'],
    ]
    if [line.split()[1:3] for line in packets] != expected:
        return 'expected the credits, then a silent Respawn, exact position and loading-start'
    if packets[1].split()[-1] != 'minecraft:overworld':
        return 'expected the destination to be the Overworld'
    expected_yaw = 'c2340000' if configured else '42b40000'
    if packets[2].split()[-2] != expected_yaw:
        return 'expected the spawn facing to replace the End facing'
    return None


def main():
    for spawn in ('world', 'configured'):
        lines = locator.one_player(
            f'{NAME}-{spawn}', script(spawn == 'configured'), shown,
            lambda packets, trace: check(packets, trace, configured=spawn == 'configured'),
            f'End credits respawn at the {spawn} spawn', properties={'gamemode': 'survival'},
        )
        print(f'{spawn} spawn: {len(lines)} ordered packet records identical')


if __name__ == '__main__':
    try:
        main()
    except AssertionError as error:
        sys.exit(f'{NAME}: {error}')
