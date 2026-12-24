"""Drive one dedicated server through data packs, reloads, crafting, loot, drops and restarts.

Usage: item_live_check.py BIN_DIR WORK_DIR OUT_JSON [EXISTING_WORLD_DIR]
Writes every answer in order, so two builds' answers can be compared, and the memory after each reload.
"""
import argparse, json, os, re, shutil, sys, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
bin_dir, work, out = (Path(p).resolve() for p in sys.argv[1:4])
old = Path(sys.argv[4]).resolve() if len(sys.argv) > 4 else None
os.environ['SUNRISE_BENCH_BIN'] = str(bin_dir)
import server_bench as bench

PACK = {
    'pack.mcmeta': {'pack': {'description': 'item live check', 'min_format': 1, 'max_format': 9999}},
    'data/live/tags/item/rods.json': {'values': ['minecraft:stick', 'minecraft:blaze_rod']},
    'data/minecraft/tags/item/planks.json': {'replace': True, 'values': ['minecraft:oak_planks', 'minecraft:diamond']},
    'data/minecraft/tags/entity_type/undead.json': {'values': ['minecraft:cow']},
    'data/live/recipe/rods.json': {'type': 'minecraft:crafting_shapeless', 'ingredients': ['#live:rods', '#live:rods'],
                                   'result': {'id': 'minecraft:emerald', 'count': 3}},
    'data/live/loot_table/box.json': {'type': 'minecraft:chest', 'pools': [{'rolls': 1, 'entries': [
        {'type': 'minecraft:tag', 'items': '#live:rods', 'expand': False}]}]},
}
answers, memory = [], []


def start():
    server = bench.Server([bin_dir / 'sunrise-server', '--dir', work, 'run'], work, work.parent / f'{work.name}.log')
    server.wait_for(bench.DONE, 120)
    return server


def ask(server, line, wait=0.12):
    seen = server.count()
    server.console(line)
    time.sleep(wait)
    said = [re.sub(r'^.*?(?:INFO|WARN|ERROR)\]: ', '', l) for l in server.since(seen)]
    # How many a mob drops is rolled.
    answers.append([line, [re.sub(r'Count: \d+', 'Count', l) for l in said] if 'beef' in line else said])
    return said


def rss(server):
    return round(bench.tree_usage(server.process.pid)[0] / 1e6, 1)


def reload(server, line='reload'):
    seen = server.count()
    server.console(line)
    server.wait_for(r'Loaded \d+ advancements|Reloading|[Ee]nabl|[Dd]isabl', 60, seen)
    time.sleep(1.5)


def craft(server, item, count_of):
    ask(server, 'kill @e[type=item]')
    ask(server, 'setblock 4 101 0 air')
    ask(server, 'setblock 4 100 0 crafter')
    for slot in (0, 1):
        ask(server, f'item replace block 4 100 0 container.{slot} with {item}')
    ask(server, 'setblock 4 101 0 redstone_block', 1.5)
    for want in count_of:
        ask(server, f'execute if items entity @e[type=item] contents {want}')
    ask(server, 'setblock 4 100 0 air')


def checks(server):
    for x, item in enumerate(['stick', 'blaze_rod', 'diamond', 'oak_planks', 'birch_planks']):
        ask(server, f'item replace block 0 100 0 container.{x} with minecraft:{item} 5')
    for tag in ('live:rods', 'minecraft:planks', 'minecraft:logs', 'minecraft:swords'):
        ask(server, f'execute if items block 0 100 0 container.* #{tag}')
    craft(server, 'minecraft:stick', ['minecraft:emerald', 'minecraft:stick'])
    craft(server, 'minecraft:oak_planks', ['minecraft:oak_slab', 'minecraft:stick'])
    ask(server, 'setblock 8 100 0 chest')
    ask(server, 'loot insert 8 100 0 loot live:box')
    ask(server, 'data get block 8 100 0 Items')
    ask(server, 'summon cow 12 101 0 {NoAI:1b}')
    ask(server, 'execute if entity @e[type=#minecraft:undead]')
    ask(server, 'kill @e[type=item]')
    ask(server, 'kill @e[type=cow]', 1.5)
    ask(server, 'execute if items entity @e[type=item] contents minecraft:beef[minecraft:max_stack_size=64]')
    ask(server, 'summon zombie 12 101 0 {NoAI:1b,equipment:{mainhand:{id:"minecraft:iron_sword",count:1,components:{"minecraft:damage":7}}}}')
    ask(server, 'data get entity @e[type=zombie,limit=1] equipment')
    ask(server, 'kill @e[type=zombie]')


shutil.rmtree(work, ignore_errors=True)
if old:
    shutil.copytree(old, work, ignore=shutil.ignore_patterns('session.lock', '*.sock', 'engine.json'))
else:
    work.mkdir(parents=True)
    props = dict(bench.PROPERTIES, **{'server-port': str(bench.lab.free_port()), 'level-type': 'minecraft\\:flat',
                                      'pause-when-empty-seconds': '-1', 'generate-structures': 'false'})
    (work / 'server.properties').write_text(''.join(f'{k}={v}\n' for k, v in props.items()))
    (work / 'eula.txt').write_text('eula=true\n')
    bench.server_command('sunrise', work, argparse.Namespace(heap='1g'))
server = start()
try:
    level = next(p.parent for p in work.rglob('level.dat'))
    if old:
        answers.append(['-- existing world', []])
        checks(server)
    else:
        ask(server, 'gamerule spawn_mobs false')
        ask(server, 'forceload add 0 0', 2)
        ask(server, 'fill -2 99 -4 16 99 4 stone')
        ask(server, 'setblock 0 100 0 chest')
        answers.append(['-- vanilla', []])
        checks(server)
        for name, body in PACK.items():
            (level / 'datapacks/live' / name).parent.mkdir(parents=True, exist_ok=True)
            (level / 'datapacks/live' / name).write_text(json.dumps(body))
        answers.append(['-- pack on', []])
        reload(server)
        ask(server, 'datapack list enabled')
        checks(server)
        answers.append(['-- pack off', []])
        reload(server, 'datapack disable "file/live"')
        checks(server)
        reload(server, 'datapack enable "file/live"')
        answers.append(['-- pack on again', []])
        checks(server)
        memory.append(rss(server))
        for _ in range(10):
            reload(server)
            memory.append(rss(server))
        answers.append(['-- after ten reloads', []])
        checks(server)
        server.stop()
        server = start()
        answers.append(['-- restarted', []])
        checks(server)
finally:
    server.stop()
log = (work.parent / f'{work.name}.log').read_text()
out.write_text(json.dumps({'answers': answers, 'memory_mb': memory, 'exit': server.process.returncode,
                           'panics': re.findall(r'.*(?:panicked|DIFFERENT).*', log)}, indent=1))
print('memory', memory, 'exit', server.process.returncode)
