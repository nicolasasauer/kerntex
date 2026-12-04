import 'package:flutter/material.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// What the user chose for the app (not for one project), kept across starts.
class Settings extends ChangeNotifier {
  Settings(this._prefs);

  static Future<Settings> load() async => Settings(await SharedPreferences.getInstance());

  final SharedPreferences _prefs;

  /// Follows the system by default (DESIGN.md, rule 5).
  ThemeMode get themeMode => ThemeMode.values.asNameMap()[_prefs.getString('theme')] ?? ThemeMode.system;
  set themeMode(ThemeMode mode) => _set(() => _prefs.setString('theme', mode.name));

  /// Editor font size in px.
  int get fontSize => _prefs.getInt('fontSize') ?? 15;
  set fontSize(int size) => _set(() => _prefs.setInt('fontSize', size.clamp(11, 24)));

  bool get wrap => _prefs.getBool('wrap') ?? true;
  set wrap(bool on) => _set(() => _prefs.setBool('wrap', on));

  bool get spellcheck => _prefs.getBool('spellcheck') ?? true;
  set spellcheck(bool on) => _set(() => _prefs.setBool('spellcheck', on));

  /// Compile after an autosave while the document builds quickly (the
  /// compile button always saves and compiles).
  bool get autoCompile => _prefs.getBool('autoCompile') ?? true;
  set autoCompile(bool on) => _set(() => _prefs.setBool('autoCompile', on));

  void _set(void Function() write) {
    write();
    notifyListeners();
  }
}
