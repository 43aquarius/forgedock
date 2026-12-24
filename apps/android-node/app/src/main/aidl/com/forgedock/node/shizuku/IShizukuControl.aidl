package com.forgedock.node.shizuku;

interface IShizukuControl {
    void destroy() = 16777114;
    boolean ping() = 1;
    boolean injectTap(float x, float y, int count) = 2;
    boolean injectSwipe(float x1, float y1, float x2, float y2, int durationMs) = 3;
    boolean injectKeyEvent(int keyCode) = 4;
    boolean inputText(String text) = 5;
    byte[] takeScreenshotPng() = 6;
    String execShell(String command, int timeoutSec) = 7;
    String dumpUiXml() = 8;
    byte[] takeScreenshotJpeg(int maxEdge, int quality) = 9;
    boolean injectLongPress(float x, float y, int durationMs, int displayId) = 10;
    boolean injectTapDisplay(float x, float y, int count, int displayId) = 11;
    boolean injectSwipeHuman(float x1, float y1, float x2, float y2, int durationMs, int holdMs, int displayId) = 12;
    boolean injectPinch(float cx, float cy, float startDist, float endDist, int durationMs, int displayId) = 13;
    byte[] takeScreenshotJpegDisplay(int maxEdge, int quality, int displayId) = 14;
    boolean launchApp(String packageOrUri, int displayId) = 15;
    boolean unlockWithPin(String pin) = 16;
    boolean injectKeyEventDisplay(int keyCode, int displayId) = 17;
    String getTopPackage(int displayId) = 18;
}
