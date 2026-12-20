package com.forgedock.node.shizuku;

interface IShizukuControl {
    void destroy() = 16777114;
    boolean ping();
    boolean injectTap(float x, float y, int count);
    boolean injectSwipe(float x1, float y1, float x2, float y2, int durationMs);
    boolean injectKeyEvent(int keyCode);
    boolean inputText(String text);
    byte[] takeScreenshotPng();
    String execShell(String command, int timeoutSec);
    String dumpUiXml();
}
