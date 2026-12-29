package today.developing.pmconsole;

import android.app.PendingIntent;
import android.content.Intent;
import android.os.Build;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;

/**
 * A quick-settings tile that opens unified search: pull down the shade,
 * tap, and search Atlas, the Atlas Ledger, Drive and GitHub. Search has
 * no static shortcut: the manifest already carries five, which is the
 * number launchers promise to show, and the tile is this app's other
 * door for the things done most.
 */
public class SearchTileService extends TileService {
    @Override
    public void onStartListening() {
        Tile tile = getQsTile();
        if (tile != null) {
            tile.setState(Tile.STATE_INACTIVE);
            tile.updateTile();
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onClick() {
        Intent search = new Intent(this, SearchActivity.class);
        search.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startActivityAndCollapse(
                    PendingIntent.getActivity(
                            this, 0, search, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT));
        } else {
            startActivityAndCollapse(search);
        }
    }
}
