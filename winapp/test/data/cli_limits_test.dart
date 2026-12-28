import 'dart:io';
import 'dart:typed_data';

import 'package:clouddrop_app/data/engine_api.dart';
import 'package:clouddrop_app/data/fs_ops.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import '../support/fakes.dart';

void main() {
  test('downloading a big selection fits the Windows command line (32767 characters)', () async {
    final runner = FakeCliRunner();
    final api = CliEngineApi(runner, connection: 'default');
    final paths = [
      for (var i = 0; i < 1000; i++) 'C:\\Users\\me\\CloudDrop\\Photos\\2026\\Holiday\\IMG_${i + 10000}.jpg',
    ];
    await api.restore(paths);
    final longest = runner.calls
        .map((c) => c.fold<int>(0, (n, a) => n + a.length + 1))
        .reduce((a, b) => a > b ? a : b);
    expect(longest, lessThan(32767));
  });

  test('secrets are not on the command line', () async {
    final runner = FakeCliRunner();
    await CliEngineApi(runner, connection: 'default').setup(
      folder: '/f',
      driveFolder: 'CloudDrop',
      provider: 'webdav',
      secrets: {'password': 'hunter2'},
    );
    expect(runner.calls.single.join(' '), isNot(contains('hunter2')));
  });

  test('two drops of the same name at once keep both files', () async {
    final tmp = Directory.systemTemp.createTempSync('clouddrop-audit');
    addTearDown(() => tmp.deleteSync(recursive: true));
    final dest = p.join(tmp.path, 'dest');
    final sources = <String>[];
    for (final (dir, byte) in [('one', 1), ('two', 2)]) {
      final f = File(p.join(tmp.path, dir, 'video.bin'))..createSync(recursive: true);
      f.writeAsBytesSync(Uint8List(64 << 20)..fillRange(0, 64 << 20, byte));
      sources.add(f.path);
    }
    final reports = await Future.wait([for (final s in sources) copyIntoAsync(dest, [s])]);
    for (final r in reports) {
      printOnFailure('${r.items} item(s), problems: ${r.problems}');
    }
    final names = [for (final e in Directory(dest).listSync()) p.basename(e.path)]..sort();
    expect(names, ['video (2).bin', 'video.bin']);
  });
}
