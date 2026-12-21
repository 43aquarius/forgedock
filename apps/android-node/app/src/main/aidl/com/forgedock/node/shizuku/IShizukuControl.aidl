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
}
