// Updates of HDMTIDesk. The service installs them; this is for when it cannot.

import 'dart:async';

import 'package:get/get.dart';

import '../../models/platform_model.dart';

/// Whether a new version waits for someone to install it.
final hdmtiUpdatePending = false.obs;

Timer? _checkTimer;

/// Looks for a pending update now and then every few hours.
void watchHdmtiUpdate() {
  _checkTimer?.cancel();
  _checkTimer = Timer.periodic(const Duration(hours: 4), (_) => _check());
  _check();
}

void stopWatchingHdmtiUpdate() => _checkTimer?.cancel();

Future<void> _check() async {
  hdmtiUpdatePending.value =
      await bind.mainGetCommon(key: 'hdmti-update-pending') == 'true';
}

/// Downloads and installs the update, for which Windows asks for an administrator. Returns whether
/// it worked; on an installed program it is closed before that.
Future<bool> runHdmtiUpdate() async =>
    await bind.mainGetCommon(key: 'hdmti-update-now') == 'true';
