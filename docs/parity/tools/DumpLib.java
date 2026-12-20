import de.neemann.digital.draw.library.ElementLibrary;
import de.neemann.digital.draw.library.LibraryNode;
import de.neemann.digital.core.element.ElementTypeDescription;
import java.util.*;

public class DumpLib {
    static void walk(LibraryNode n, String path) {
        for (LibraryNode c : n) {
            if (c.isLeaf() || c.isDescriptionLoaded()) {
                ElementTypeDescription d = c.getDescriptionOrNull();
                if (d != null) {
                    System.out.println(path + "\t" + d.getName() + "\t" + d.getClass().getName() + "\t" + d.getTranslatedName() + "\t" + c.getName());
                } else {
                    System.out.println(path + "\t" + c.getName() + "\t<notloaded>");
                }
            } else {
                walk(c, path + "/" + c.getName());
            }
        }
    }
    public static void main(String[] a) throws Exception {
        Locale.setDefault(Locale.ENGLISH);
        System.setProperty("java.util.prefs.userRoot", a.length > 0 ? a[0] : System.getProperty("java.io.tmpdir"));
        ElementLibrary lib = new ElementLibrary();
        System.out.println("ROOT " + lib.getRoot().getName() + " libPath=" + ElementLibrary.getLibPath());
        walk(lib.getRoot(), "");
        Exception ex = lib.checkForException();
        if (ex != null) { System.err.println("EXCEPTION: " + ex); ex.printStackTrace(); }
    }
}
