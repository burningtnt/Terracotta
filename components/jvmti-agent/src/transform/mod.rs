mod injector;
mod callback;

pub use injector::*;
pub use callback::*;

pub const SEND_CALLBACK_NAME: &str = "onSend";
pub const SEND_CALLBACK_SIGNATURE: &str = "(Ljava/net/DatagramPacket;)V";
pub const RECV_CALLBACK_NAME: &str = "onReceive";
pub const RECV_CALLBACK_SIGNATURE: &str = "(Ljava/nio/channels/DatagramChannel;Ljava/net/DatagramPacket;)Z";
