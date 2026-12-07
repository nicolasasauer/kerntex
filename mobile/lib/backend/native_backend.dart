import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

import 'backend.dart';

typedef _SinkC = Void Function(Pointer<Utf8>);
typedef _StartC = Pointer<Utf8> Function(Pointer<Utf8>, Pointer<NativeFunction<_SinkC>>);
typedef _StartDart = Pointer<Utf8> Function(Pointer<Utf8>, Pointer<NativeFunction<_SinkC>>);
typedef _CallC = Void Function(Uint64, Pointer<Utf8>, Pointer<Utf8>);
typedef _CallDart = void Function(int, Pointer<Utf8>, Pointer<Utf8>);
typedef _FreeC = Void Function(Pointer<Utf8>);
typedef _FreeDart = void Function(Pointer<Utf8>);

/// The core, loaded as a library (`src-tauri/ffi`). Calls return at once and
/// run on the core's own threads; answers and events come back through one
/// callback, so the UI thread never blocks.
class NativeBackend implements Backend {
  NativeBackend._(this._call, this._free);

  /// Loads the library and prepares the core with the app's folders.
  factory NativeBackend.start({required String projects, required String data, required String cache, DynamicLibrary? library}) {
    final lib = library ?? DynamicLibrary.open(libraryName);
    final start = lib.lookupFunction<_StartC, _StartDart>('kerntex_start');
    final backend = NativeBackend._(
      lib.lookupFunction<_CallC, _CallDart>('kerntex_call'),
      lib.lookupFunction<_FreeC, _FreeDart>('kerntex_free'),
    );
    backend._sink = NativeCallable<_SinkC>.listener(backend._receive);
    final config = jsonEncode({'projects': projects, 'data': data, 'cache': cache}).toNativeUtf8();
    final error = start(config, backend._sink.nativeFunction);
    malloc.free(config);
    if (error != nullptr) {
      final text = error.toDartString();
      backend._free(error);
      backend._sink.close();
      throw AppError.fromJson(jsonDecode(text));
    }
    return backend;
  }

  /// The library's file name on this system.
  static String get libraryName {
    if (Platform.isWindows) return 'kerntex_ffi.dll';
    if (Platform.isMacOS) return 'libkerntex_ffi.dylib';
    return 'libkerntex_ffi.so';
  }

  final _CallDart _call;
  final _FreeDart _free;
  late final NativeCallable<_SinkC> _sink;
  final _pending = <int, Completer<Object?>>{};
  final _events = StreamController<BackendEvent>.broadcast();

  /// Ids never repeat across hot restarts, so a late answer to a call from
  /// before the restart can't be taken for a new one.
  int _nextId = DateTime.now().microsecondsSinceEpoch;

  void _receive(Pointer<Utf8> message) {
    final text = message.toDartString();
    _free(message);
    final Object? json;
    try {
      json = jsonDecode(text);
    } on FormatException {
      return;
    }
    if (json is! Map) return;
    final event = json['event'];
    if (event is String) {
      _events.add(BackendEvent(event, json['payload']));
      return;
    }
    final completer = _pending.remove(json['id']);
    if (completer == null) return;
    if (json['ok'] == true) {
      completer.complete(json['value']);
    } else {
      completer.completeError(AppError.fromJson(json['error']));
    }
  }

  @override
  Future<Object?> call(String command, [Map<String, Object?> args = const {}]) {
    final id = _nextId++;
    final completer = Completer<Object?>();
    _pending[id] = completer;
    final name = command.toNativeUtf8();
    final json = jsonEncode(args).toNativeUtf8();
    _call(id, name, json);
    malloc.free(name);
    malloc.free(json);
    return completer.future;
  }

  @override
  Stream<BackendEvent> get events => _events.stream;

  /// For tests: lets the process end. Calls still running are abandoned.
  void close() {
    _sink.close();
    _events.close();
  }
}
