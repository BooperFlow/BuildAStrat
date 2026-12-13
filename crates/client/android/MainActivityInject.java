//% IMPORTS
import android.view.Window;
import android.view.WindowManager;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.DisplayCutout;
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
//% END

//% MAIN_ACTIVITY_ON_CREATE
        basImmersive();
//% END

//% MAIN_ACTIVITY_ON_RESUME
        basImmersive();
//% END
