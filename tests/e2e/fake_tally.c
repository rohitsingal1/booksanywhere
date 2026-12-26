/* A stand-in for Tally, for testing without Tally. Run as setup.exe it "installs"
   itself as tally.exe. Run as tally.exe it shows the keys it gets, and:
   F2 writes E:\report.txt, F3 takes an exclusive lock on T:\company.dat, Ctrl+Q quits. */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static char text[400], note[200] = "ready";
static HANDLE lock = INVALID_HANDLE_VALUE;

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) {
    if (m == WM_KEYDOWN || m == WM_SYSKEYDOWN) {
        int ctrl = GetKeyState(VK_CONTROL) < 0, alt = GetKeyState(VK_MENU) < 0;
        if (a == VK_F2) {
            FILE *f = fopen("E:\\report.txt", "w");
            if (f) { fprintf(f, "typed: %s\n", text); fclose(f); }
            strcpy(note, f ? "exported" : "export FAILED");
        } else if (a == VK_F3) {
            if (lock == INVALID_HANDLE_VALUE)
                lock = CreateFileA("T:\\company.dat", GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_ALWAYS, 0, 0);
            strcpy(note, lock == INVALID_HANDLE_VALUE ? "company LOCKED by someone else" : "company open");
        } else if (ctrl && a == 'Q') {
            PostQuitMessage(0);
        } else if ((ctrl || alt) && a > 31 && a < 91) {
            sprintf(note, "%s%s%c", ctrl ? "Ctrl+" : "", alt ? "Alt+" : "", (int)a);
        } else if (a >= VK_F1 && a <= VK_F12) {
            sprintf(note, "F%d", (int)(a - VK_F1 + 1));
        } else if (a == VK_ESCAPE) strcpy(note, "Esc");
        FILE *f = fopen("E:\\fake.log", "a");
        if (f) { fprintf(f, "%s|%s\n", note, text); fclose(f); }
        InvalidateRect(w, 0, 1);
        if (m == WM_SYSKEYDOWN) return 0;
    }
    if (m == WM_CHAR) {
        size_t n = strlen(text);
        if (a == 8 && n) text[n - 1] = 0;
        else if (a >= 32 && a < 127 && n < sizeof text - 1) { text[n] = (char)a; text[n + 1] = 0; }
        InvalidateRect(w, 0, 1);
    }
    if (m == WM_PAINT) {
        PAINTSTRUCT p; RECT r; HDC d = BeginPaint(w, &p);
        GetClientRect(w, &r);
        SelectObject(d, CreateFontA(34, 0, 0, 0, 600, 0, 0, 0, 0, 0, 0, 0, 0, "Liberation Sans"));
        TextOutA(d, 40, 40, "Stand-in for Tally (test program)", 33);
        TextOutA(d, 40, 110, text, (int)strlen(text));
        TextOutA(d, 40, 180, note, (int)strlen(note));
        MoveToEx(d, 2, 2, 0); LineTo(d, r.right - 3, 2); LineTo(d, r.right - 3, r.bottom - 3); LineTo(d, 2, r.bottom - 3); LineTo(d, 2, 2);
        EndPaint(w, &p);
        return 0;
    }
    if (m == WM_DESTROY) PostQuitMessage(0);
    return DefWindowProcA(w, m, a, b);
}

int WINAPI WinMain(HINSTANCE i, HINSTANCE x, LPSTR c, int s) {
    char me[MAX_PATH];
    GetModuleFileNameA(0, me, MAX_PATH);
    if (strstr(me, "setup")) {
        CreateDirectoryA("C:\\Program Files\\TallyPrime", 0);
        CopyFileA(me, "C:\\Program Files\\TallyPrime\\tally.exe", 0);
        MessageBoxA(0, "Stand-in installed. Press Enter.", "Setup", 0);
        return 0;
    }
    WNDCLASSA k = {0};
    k.lpfnWndProc = proc; k.hInstance = i; k.lpszClassName = "fake"; k.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    k.hCursor = LoadCursor(0, IDC_ARROW);
    RegisterClassA(&k);
    HWND w = CreateWindowA("fake", "Tally", WS_POPUP, 0, 0, GetSystemMetrics(0), GetSystemMetrics(1), 0, 0, i, 0);
    ShowWindow(w, SW_SHOWMAXIMIZED);
    SetForegroundWindow(w);
    MSG m;
    while (GetMessageA(&m, 0, 0, 0) > 0) { TranslateMessage(&m); DispatchMessageA(&m); }
    return 0;
}
