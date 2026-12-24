// What moves with the music in the player (the phone's `player:coverMotion`: spectrum/
// SpectrumAnalyzer.kt, SpectrumView.kt, SpectrumExtras.kt, components/Spectrum.tsx; the desktop's
// src/audio/spectrum.rs and src/spectrum): its choices and key, every number those files work with,
// read out of them rather than copied, where each choice is drawn about the cover, the record and
// the cassette (Spectrum.tsx's shapeOf), the colour it is drawn in (motionColourOf), and
// what the phone's own code makes of made-up music: the Kotlin compiled as it is with
// scripts/spectrum/Stubs.kt for what it takes from Android (the Kotlin compiler Gradle keeps for
// the phone's build), the parts of SpectrumView.kt that work out what is shown lifted out of it
// unchanged. Run by scripts/export-phone.mjs.

import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const KOTLIN = 'modules/jukebox-audio/android/src/main/java/expo/modules/jukeboxaudio/spectrum';

/** Every `const val` of a Kotlin file that is a number, by name, as Kotlin works it out (`1f / 32` too). */
function constantsOf(source, file) {
  const found = {};
  for (const [, name, written] of source.matchAll(/const val (\w+) = ([-\d_.fFL /*+()]+)$/gm)) {
    found[name] = Function(`return ${written.replaceAll('_', '').replace(/(\d)[fFL]\b/g, '$1')}`)();
  }
  if (Object.keys(found).length === 0) throw new Error(`no constants in ${file}`);
  return found;
}

/** A function of SpectrumView.kt's, as it is written there: to its closing brace, or to the blank line after one written as `=`. */
function lift(source, name) {
  const lines = source.split('\n');
  const start = lines.findIndex((line) => line.startsWith(`  private fun ${name}(`));
  if (start < 0) throw new Error(`${name} is not in SpectrumView.kt`);
  const first = lines[start].trimEnd();
  let end = start;
  if (first.endsWith('{')) while (lines[end] !== '  }') end++;
  else if (first.endsWith('=')) while (lines[end + 1]?.trim() !== '') end++;
  return lines.slice(start, end + 1).join('\n').replace(/^  private fun /, '  fun ');
}

/** The jars of the Kotlin compiler Gradle keeps for the phone's build. */
function kotlinJars() {
  const cache = join(homedir(), '.gradle/caches/modules-2/files-2.1');
  const jar = (group, name) => {
    const folder = join(cache, group, name);
    if (!existsSync(folder)) throw new Error(`${group}:${name} is not in Gradle's cache: build the phone once`);
    const versions = readdirSync(folder).sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
    for (const version of versions.reverse()) {
      for (const hash of readdirSync(join(folder, version))) {
        const file = readdirSync(join(folder, version, hash)).find((one) => one.endsWith('.jar') && !one.includes('sources'));
        if (file) return { version, path: join(folder, version, hash, file) };
      }
    }
    throw new Error(`no jar of ${group}:${name}`);
  };
  const compiler = jar('org.jetbrains.kotlin', 'kotlin-compiler-embeddable');
  // The compiler's own version of everything that has to match it.
  const of = (group, name) => {
    const folder = join(cache, group, name, compiler.version);
    if (!existsSync(folder)) return jar(group, name).path;
    for (const hash of readdirSync(folder)) {
      const file = readdirSync(join(folder, hash)).find((one) => one.endsWith('.jar') && !one.includes('sources'));
      if (file) return join(folder, hash, file);
    }
    return jar(group, name).path;
  };
  const stdlib = of('org.jetbrains.kotlin', 'kotlin-stdlib');
  return {
    stdlib,
    compiler: [
      compiler.path,
      stdlib,
      of('org.jetbrains.kotlin', 'kotlin-script-runtime'),
      of('org.jetbrains.kotlin', 'kotlin-reflect'),
      of('org.jetbrains.kotlin', 'kotlin-daemon-embeddable'),
      jar('org.jetbrains.intellij.deps', 'trove4j').path,
      jar('org.jetbrains.kotlinx', 'kotlinx-coroutines-core-jvm').path,
      jar('org.jetbrains', 'annotations').path,
    ],
  };
}

export default async function spectrum(android, write) {
  const read = (file) => readFileSync(`${android}/${file}`, 'utf8');
  const analyzerFile = `${KOTLIN}/SpectrumAnalyzer.kt`;
  const viewFile = `${KOTLIN}/SpectrumView.kt`;
  const extrasFile = `${KOTLIN}/SpectrumExtras.kt`;
  const view = read(viewFile);
  const extras = read(extrasFile);

  // The parts of the view that work out what is shown, lifted out whole into a class of their own.
  const companion = view.match(/^  companion object \{\n[\s\S]*?^  \}$/m)?.[0];
  if (!companion) throw new Error('the companion object is not in SpectrumView.kt');
  const parts = `// Lifted out of ${viewFile} by scripts/spectrum/export.mjs.
package expo.modules.jukeboxaudio.spectrum

import kotlin.math.*

class ViewParts {
  var mode = "ripple"
  val heard = Heard()
  val shown = FloatArray(SpectrumAnalyzer.BANDS)
  val line = FloatArray(SpectrumAnalyzer.WAVE)
  val closedLine = FloatArray(SpectrumAnalyzer.WAVE)
  val seam = FloatArray(SEAM * 2)
  var loud = 0f
  var bassAverage = 0f
  var lastBeatNs = 0L
  val rings = LongArray(MOST_RINGS)
  var ringCount = 0
  var breath = 0f
  var breathBase = 0f

${['settle', 'eased', 'toward', 'breathe', 'listen', 'closed', 'swung'].map((name) => lift(view, name)).join('\n\n')}

${companion}
}
`;
  const work = mkdtempSync(join(tmpdir(), 'jukebox-spectrum-'));
  let outputs;
  try {
    writeFileSync(join(work, 'ViewParts.kt'), parts);
    const { stdlib, compiler } = kotlinJars();
    const sources = [
      `${android}/${analyzerFile}`,
      `${android}/${extrasFile}`,
      join(work, 'ViewParts.kt'),
      ...['Stubs.kt', 'SystemClock.kt', 'C.kt', 'SpectrumOutputs.kt'].map((file) => join(here, file)),
    ];
    const classes = join(work, 'classes');
    mkdirSync(classes);
    execFileSync('java', ['-cp', compiler.join(':'), 'org.jetbrains.kotlin.cli.jvm.K2JVMCompiler', '-no-stdlib', '-no-reflect', '-classpath', stdlib, '-d', classes, ...sources], { stdio: ['ignore', 'ignore', 'inherit'] });
    outputs = JSON.parse(execFileSync('java', ['-cp', `${classes}:${stdlib}`, 'expo.modules.jukeboxaudio.spectrum.SpectrumOutputsKt'], { maxBuffer: 1 << 26 }).toString());
  } finally {
    rmSync(work, { recursive: true, force: true });
  }

  // Spectrum.tsx: its numbers, where each choice is drawn, and the colours it is drawn in.
  const tsxFile = 'src/components/Spectrum.tsx';
  const tsx = read(tsxFile);
  const value = (name) => {
    const found = tsx.match(new RegExp(`^(?:export )?const ${name}(?:: [^=]+)? = ([^;]+);`, 'm'))?.[1];
    if (found == null) throw new Error(`${name} is not in ${tsxFile}`);
    return Function(`return ${found}`)();
  };
  const liftTs = (name) => {
    const found = tsx.match(new RegExp(`^(?:export )?function ${name}\\([\\s\\S]*?^}$`, 'm'))?.[0];
    if (!found) throw new Error(`${name} is not in ${tsxFile}`);
    return stripTypeScriptTypes(found.replace(/^export /, ''));
  };
  const names = ['EDGE_ROOM', 'BREATH_ROOM', 'PUNCH_ROOM', 'GLASS_STRENGTH', 'CASSETTE_INSET', 'UNDER_CASSETTE', 'RECORD_BLACK', 'DARK_GROUND', 'SCOPE_LIGHT', 'SCOPE_DARK', 'SCOPE_CHROMA', 'GREY'];
  const numbers = Object.fromEntries(names.map((name) => [name, value(name)]));
  const colour = await import(`${android}/src/lib/theme/colour.ts`);
  const cassetteCorner = new Function(`return ${stripTypeScriptTypes(tsx.match(/^const cassetteCorner = ([^;]+);$/m)?.[1] ?? 'undefined')}`)();
  if (typeof cassetteCorner !== 'function') throw new Error(`cassetteCorner is not in ${tsxFile}`);
  const shapeOf = new Function('CASSETTE_INSET', 'UNDER_CASSETTE', 'cassetteCorner', `${liftTs('shapeOf')}; return shapeOf;`)(numbers.CASSETTE_INSET, numbers.UNDER_CASSETTE, cassetteCorner);
  const roomTaken = new Function('EDGE_ROOM', 'BREATH_ROOM', 'PUNCH_ROOM', `${liftTs('roomTaken')}; return roomTaken;`)(numbers.EDGE_ROOM, numbers.BREATH_ROOM, numbers.PUNCH_ROOM);
  const motionColourOf = new Function('toLch', 'fromLch', ...names, `${liftTs('motionColourOf')}; return motionColourOf;`)(colour.toLch, colour.fromLch, ...names.map((name) => numbers[name]));

  const motionsSource = read('src/lib/ui/coverLook.ts').match(/^export const MOTIONS: readonly CoverMotion\[\] = (\[[^\]]*\]);$/m)?.[1];
  if (!motionsSource) throw new Error('MOTIONS is not in coverLook.ts');
  const motions = Function(`return ${motionsSource}`)();
  // Read as it is written there: the database's file asks for the phone's SQLite.
  const key = read('src/lib/db/index.ts').match(/^  coverMotion: '([^']+)',$/m)?.[1];
  if (!key) throw new Error('coverMotion is not in the settings of db/index.ts');
  const faces = ['cover', 'record', 'cassette'];
  // Each that is drawn about what stands there, for each that can stand there, at a size of 300;
  // the cover's own corner, the theme's, given as -1 for the desktop to put its own in.
  const shapes = Object.fromEntries(
    motions
      .filter((motion) => !['none', 'sparks', 'aurora', 'breathe'].includes(motion))
      .map((motion) => [motion, Object.fromEntries(faces.map((face) => [face, shapeOf(motion, face, 300, -1)]))]),
  );
  const covers = ['#ff3366', '#203040', '#808080', '#f0e0c0', '#123456', '#7a7a78', '#00ff88', null];
  const grounds = ['#111113', '#f5f5f5', '#202024', null, '#ff3366'];

  write('spectrum.json', {
    key,
    motions,
    analyzer: constantsOf(read(analyzerFile), analyzerFile),
    view: constantsOf(view, viewFile),
    extras: constantsOf(extras, extrasFile),
    numbers,
    shapes,
    roomTaken: Object.fromEntries(motions.map((motion) => [motion, roomTaken(motion)])),
    motionColourOf: covers.flatMap((main) => grounds.map((ground) => [main, ground, motionColourOf(main, ground)])),
  }, 'data');
  // Only the tests read these, and they are most of half a megabyte laid out.
  write('spectrum-outputs.json', outputs, 'data', true);
}

// Alone: node --no-warnings scripts/spectrum/export.mjs [path to the Android repo]
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const android = resolve(here, '../..', process.argv[2] ?? '../jukebox');
  await spectrum(android, (name, value, folder = 'theme', compact = false) => {
    writeFileSync(resolve(here, '../..', folder, name), JSON.stringify(value, null, compact ? 0 : 2) + '\n');
    console.log(`${folder}/${name}`);
  });
}
