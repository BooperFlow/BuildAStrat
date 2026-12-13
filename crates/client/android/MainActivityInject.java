//% IMPORTS
import android.view.Window;
import android.view.WindowManager;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.DisplayCutout;
import android.content.pm.PackageInstaller;
import android.app.PendingIntent;
import android.net.Uri;
import android.provider.Settings;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
//% END

//% MAIN_ACTIVITY_BODY
    // Полный экран: системные панели скрыты (появляются свайпом от края),
    // картинка заходит и в область выреза камеры.
    private void basImmersive() {
        Window w = getWindow();
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams lp = w.getAttributes();
            // 3 = ALWAYS (API 30+), 1 = SHORT_EDGES
            lp.layoutInDisplayCutoutMode = Build.VERSION.SDK_INT >= 30 ? 3 : 1;
            w.setAttributes(lp);
        }
        if (Build.VERSION.SDK_INT >= 30) {
            w.setDecorFitsSystemWindows(false);
            WindowInsetsController c = w.getInsetsController();
            if (c != null) {
                c.hide(WindowInsets.Type.systemBars());
                c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            // IMMERSIVE_STICKY | FULLSCREEN | HIDE_NAVIGATION | LAYOUT_*
            w.getDecorView().setSystemUiVisibility(0x1000 | 0x4 | 0x2 | 0x400 | 0x200 | 0x100);
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            basImmersive();
        }
    }

    // Безопасные отступы от выреза камеры, px: слева, сверху, справа, снизу.
    public int[] basSafeInsets() {
        int[] r = new int[4];
        if (Build.VERSION.SDK_INT >= 28) {
            WindowInsets wi = getWindow().getDecorView().getRootWindowInsets();
            if (wi != null) {
                DisplayCutout d = wi.getDisplayCutout();
                if (d != null) {
                    r[0] = d.getSafeInsetLeft();
                    r[1] = d.getSafeInsetTop();
                    r[2] = d.getSafeInsetRight();
                    r[3] = d.getSafeInsetBottom();
                }
            }
        }
        return r;
    }

    // ---- Автообновление: APK качается в фоне, ставится системным установщиком ----
    private volatile String basUpdState = "idle";
    private volatile long basUpdDone = 0;
    private volatile long basUpdTotal = 0;

    public String basUpdateState() {
        return basUpdState;
    }

    public float basUpdateProgress() {
        return basUpdTotal > 0 ? (float) basUpdDone / (float) basUpdTotal : 0f;
    }

    private File basApkFile() {
        return new File(getCacheDir(), "update.apk");
    }

    public void basUpdateDownload(final String url) {
        if (basUpdState.equals("downloading")) {
            return;
        }
        basUpdState = "downloading";
        basUpdDone = 0;
        basUpdTotal = 0;
        new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    String u = url;
                    HttpURLConnection c = null;
                    // GitHub отдаёт файл через перенаправления
                    for (int i = 0; i < 6; i++) {
                        c = (HttpURLConnection) new URL(u).openConnection();
                        c.setInstanceFollowRedirects(false);
                        c.setRequestProperty("User-Agent", "buildastrat-updater");
                        int code = c.getResponseCode();
                        if (code >= 300 && code < 400) {
                            u = c.getHeaderField("Location");
                            c.disconnect();
                            continue;
                        }
                        if (code != 200) {
                            throw new Exception("HTTP " + code);
                        }
                        break;
                    }
                    basUpdTotal = c.getContentLength();
                    File tmp = new File(getCacheDir(), "update.apk.part");
                    InputStream in = c.getInputStream();
                    OutputStream out = new FileOutputStream(tmp);
                    byte[] buf = new byte[65536];
                    int n;
                    while ((n = in.read(buf)) > 0) {
                        out.write(buf, 0, n);
                        basUpdDone += n;
                    }
                    out.close();
                    in.close();
                    if (!tmp.renameTo(basApkFile())) {
                        throw new Exception("не удалось сохранить файл");
                    }
                    basUpdState = "ready";
                } catch (Exception e) {
                    basUpdState = "fail: " + e.getMessage();
                }
            }
        }).start();
    }

    // Запустить установку скачанного APK. Возвращает "" или текст ошибки.
    public String basUpdateInstall() {
        if (Build.VERSION.SDK_INT >= 26 && !getPackageManager().canRequestPackageInstalls()) {
            // один раз: разрешить игре ставить обновления
            Intent i = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + getPackageName()));
            startActivity(i);
            return "Разрешите установку обновлений для BuildAStrat и нажмите «Установить» ещё раз";
        }
        try {
            PackageInstaller pi = getPackageManager().getPackageInstaller();
            PackageInstaller.SessionParams sp = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            sp.setAppPackageName(getPackageName());
            int id = pi.createSession(sp);
            PackageInstaller.Session session = pi.openSession(id);
            File f = basApkFile();
            OutputStream out = session.openWrite("base.apk", 0, f.length());
            InputStream in = new FileInputStream(f);
            byte[] buf = new byte[65536];
            int n;
            while ((n = in.read(buf)) > 0) {
                out.write(buf, 0, n);
            }
            session.fsync(out);
            in.close();
            out.close();
            Intent cb = new Intent(this, MainActivity.class);
            cb.setAction("com.booperflow.buildastrat.INSTALL");
            int flags = PendingIntent.FLAG_UPDATE_CURRENT;
            if (Build.VERSION.SDK_INT >= 31) {
                flags |= 0x02000000; // FLAG_MUTABLE: система допишет статус
            }
            PendingIntent p = PendingIntent.getActivity(this, 0, cb, flags);
            session.commit(p.getIntentSender());
            session.close();
            basUpdState = "installing";
            return "";
        } catch (Exception e) {
            return "Ошибка установки: " + e.getMessage();
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (intent == null || !"com.booperflow.buildastrat.INSTALL".equals(intent.getAction())) {
            return;
        }
        int st = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, -999);
        if (st == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent confirm = (Intent) intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (confirm != null) {
                startActivity(confirm);
            }
        } else if (st == PackageInstaller.STATUS_SUCCESS) {
            basUpdState = "installed";
        } else {
            basUpdState = "fail: " + intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
        }
    }
//% END

//% MAIN_ACTIVITY_ON_CREATE
        basImmersive();
//% END

//% MAIN_ACTIVITY_ON_RESUME
        basImmersive();
//% END
