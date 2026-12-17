import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:window_manager/window_manager.dart';
import 'package:window_size/window_size.dart' as window_size;

// The panel asks for a size while the window may still be being shown, so both calls below use the
// last one asked for.
Size _hdmtiPanelSize = kHdmtiPanelSize;
bool _hdmtiPanelCollapsed = false;

// Bottom right corner of the open panel, kept while it is collapsed to open in the same place.
Offset? _hdmtiPanelOpenCorner;

/// Removes the window frame of the session panel, which Windows draws as a light border.
Future<void> prepareHdmtiPanelWindow() async {
  if (!kUseCompatibleUiMode) {
    await windowManager.setAsFrameless();
    await windowManager.setHasShadow(true);
  }
  // The default minimum is wider than the collapsed panel.
  await windowManager.setMinimumSize(kHdmtiPanelTabSize);
}

/// Resizes the HDMTIDesk Cliente session panel around its bottom right corner, so it stays where the
/// person dragged it. The collapsed panel goes to the right edge of the screen.
Future<void> resizeHdmtiPanel(Size size, {bool collapsed = false}) {
  _hdmtiPanelSize = size;
  _hdmtiPanelCollapsed = collapsed;
  return _setHdmtiPanelBounds(moveToCorner: false);
}

/// Puts the panel at the bottom right of the work area.
Future<void> moveHdmtiPanelToCorner() =>
    _setHdmtiPanelBounds(moveToCorner: true);

Future<void> _setHdmtiPanelBounds({required bool moveToCorner}) async {
  window_size.PlatformWindow? window;
  try {
    window = await window_size.getWindowInfo();
  } catch (e) {
    debugPrint('Failed to get the session panel screen: $e');
  }
  final size = _hdmtiPanelSize;
  final screen = window?.screen;
  if (window == null || screen == null) {
    await windowManager.setSizeAlignment(size, Alignment.bottomRight);
    return;
  }

  final area = screen.visibleFrame;
  final scaledSize = size * window.scaleFactor;
  final margin = 12 * window.scaleFactor;
  var corner = moveToCorner
      ? area.bottomRight - Offset(margin, margin)
      : _hdmtiPanelOpenCorner ?? window.frame.bottomRight;
  if (_hdmtiPanelCollapsed) {
    _hdmtiPanelOpenCorner = corner;
    corner = Offset(area.right, corner.dy);
  } else {
    _hdmtiPanelOpenCorner = null;
  }
  final left = (corner.dx - scaledSize.width)
      .clamp(area.left, max(area.left, area.right - scaledSize.width));
  final top = (corner.dy - scaledSize.height)
      .clamp(area.top, max(area.top, area.bottom - scaledSize.height));
  await windowManager.setBounds(
    Rect.fromLTWH(
        left.toDouble(), top.toDouble(), scaledSize.width, scaledSize.height),
    ignoreDevicePixelRatio: true,
  );
}

Future<void> setWindowsCmWindowBounds(Size size) async {
  window_size.PlatformWindow? window;
  try {
    window = await window_size.getWindowInfo();
  } catch (e) {
    debugPrint('Failed to get the CM window screen: $e');
  }
  final screen = window?.screen;
  if (window == null || screen == null) {
    await windowManager.setSizeAlignment(size, Alignment.topRight);
    return;
  }

  // Keep monitor coordinates and window dimensions in physical pixels.
  final scaledSize = size * window.scaleFactor;
  await windowManager.setBounds(
    Rect.fromLTWH(
      screen.visibleFrame.right - scaledSize.width,
      screen.visibleFrame.top,
      scaledSize.width,
      scaledSize.height,
    ),
    ignoreDevicePixelRatio: true,
  );
}
