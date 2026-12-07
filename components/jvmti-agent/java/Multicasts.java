package net.burningtnt.terracotta;

import java.io.IOException;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.reflect.AccessibleObject;
import java.lang.reflect.Field;
import java.net.DatagramPacket;
import java.net.InetAddress;
import java.nio.channels.DatagramChannel;
import java.util.Map;

/**
 * Provides multicast packet interception and membership detection, with
 * a frankly disgraceful amount of compatibility machinery for Java 8.
 *
 * <p>Java 8 compatibility has forced this class to make compromises that
 * should never have been necessary:
 *
 * <ul>
 *   <li>Instead of using a proper, supported API to inspect multicast
 *       membership, we must reach directly into {@code sun.nio.ch},
 *       an internal JDK package that was never intended to be a public
 *       contract.</li>
 *   <li>Instead of accessing multicast membership through a stable
 *       interface, we must reflectively locate {@code DatagramChannelImpl},
 *       {@code MembershipRegistry}, {@code registry}, and {@code groups},
 *       then hope that the JDK implementation has not changed underneath
 *       us.</li>
 *   <li>Instead of using {@code MethodHandles.privateLookupIn}, which
 *       does not exist in Java 8, we must obtain privileged access through
 *       native code and manufacture the access conditions required to
 *       unreflect private fields.</li>
 *   <li>Instead of relying on a proper multicast interception API, we must
 *       infer membership from private implementation details and silently
 *       give up whenever those details cannot be accessed.</li>
 *   <li>Instead of using modern language and library facilities, we must
 *       remain within the constraints of Java 8, dragging obsolete
 *       compatibility requirements into code that would otherwise be
 *       considerably simpler.</li>
 * </ul>
 *
 * <p>The native {@code setAccessible} method is not an optimization, nor
 * is it an elegant abstraction. It is a workaround for the fact that
 * ordinary Java reflection cannot reliably grant itself the privileges
 * this implementation requires. We have to cross the JNI boundary merely
 * to recover access to fields that the runtime already possesses.
 *
 * <p>And for what? To inspect a multicast membership registry that the JDK
 * itself maintains, using implementation details that can break between
 * runtime versions, because Java 8 compatibility leaves us without a
 * reasonable supported alternative.
 *
 * <p>This is not good API design. This is not good encapsulation. This is
 * not what reflection or method handles should have to look like. It is
 * compatibility debt imposed on application developers, who are then
 * expected to absorb the maintenance cost, the fragility, and the
 * inevitable debugging sessions whenever an implementation detail changes.
 *
 * <p>Every reflective lookup, every private field name, every native
 * access-control workaround, and every defensive fallback in this class
 * exists because the supported interfaces are insufficient for the job
 * on Java 8. None of this complexity is something to be proud of.
 *
 * <p><b>Java 8 compatibility is the reason this class is this ugly.
 * The developer is not apologizing for the ugliness; the developer is
 * furious that it was necessary in the first place.</b>
 *
 * <p>Implementation details are not APIs. Unfortunately, compatibility
 * requirements have made them our APIs.
 *
 * @author Burning_TNT
 */
public final class Multicasts {
    private Multicasts() {
    }

    private static final Class<?> CLASS_DCI;
    private static final MethodHandle REGISTRY, GROUPS;

    private static final InetAddress V4, V6;

    static {
        try {
            V4 = InetAddress.getByAddress(null, new byte[]{(byte) 224, 0, 2, 60});
            V6 = InetAddress.getByAddress(
                    null,
                    new byte[] {
                            (byte) 0xFF, 0x75, 0x02, 0x30,
                            0, 0, 0, 0, 0, 0, 0, 0,
                            0, 0, 0x00, 0x60
                    }
            );

            CLASS_DCI = Class.forName("sun.nio.ch.DatagramChannelImpl");
            Class<?> mr = Class.forName("sun.nio.ch.MembershipRegistry");

            Field registry = CLASS_DCI.getDeclaredField("registry");
            setAccessible(registry);
            REGISTRY = MethodHandles.lookup().unreflectGetter(registry);

            Field groups = mr.getDeclaredField("groups");
            setAccessible(groups);
            GROUPS = MethodHandles.lookup()
                    .unreflectGetter(groups);
        } catch (ReflectiveOperationException | IOException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    public static void onSend(DatagramPacket packet) {
        InetAddress address = packet.getAddress();
        if (V4.equals(address) || V6.equals(address)) {
            onSend(packet.getData(), packet.getOffset(), packet.getLength());
        }
    }

    public static boolean onReceive(DatagramChannel channel, DatagramPacket packet) {
        if (!CLASS_DCI.isInstance(channel)) {
            return false;
        }

        Map<?, ?> groups;
        try {
            groups = (Map<?, ?>) GROUPS.invoke(REGISTRY.invoke(channel));
        } catch (Throwable e) {
            return false;
        }
        if (!groups.containsKey(V4) && !groups.containsKey(V6)) {
            return false;
        }

        if (System.currentTimeMillis() / 100 % 10 != 0) {
            return false;
        }

        byte[] array = onReceive();
        if (array != null) {
            packet.setData(array.clone());
        }
        return true;
    }

    private static native void onSend(byte[] value, int offset, int length);

    private static native byte[] onReceive();

    private static native void setAccessible(AccessibleObject object);
}
