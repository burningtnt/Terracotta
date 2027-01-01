use crate::transform::*;
use anyhow::Context;
use jbytecode::{ReferencePool, make_scope};
use jbytecode::bytecode::Opcode;
use jbytecode::bytecode::tree::{FrameNode, InsnNode};
use std::ffi::CStr;

pub const DATAGRAM_SOCKET_ADAPTER: &CStr = c"sun/nio/ch/DatagramSocketAdaptor";
const PACKET_METHOD: &str = "(Ljava/net/DatagramPacket;)V";

pub fn transform_datagram_socket_adapter(class_bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    let callback_class = callback_class_name();
    let storage = ReferencePool::new();
    make_scope!(scope);
    let mut class = scope.parse(class_bytes)?;

    let mut send = class.find_method("send", PACKET_METHOD)
        .context("Cannot locate send(Ljava/net/DatagramPacket;)V")?
        .code().context("Cannot access send bytecode")?
        .resolve_structure(&class)?;
    let entry = send.instructions.first().context("Empty send method")?;
    send.instructions.insert_many_before(entry, [
        InsnNode::aload(1),
        InsnNode::invoke_static(callback_class.as_str(), SEND_CALLBACK_NAME, SEND_CALLBACK_SIGNATURE),
    ])?;
    class.replace_method_code("send", PACKET_METHOD, send, &storage, Default::default())?;

    let mut receive = class.find_method("receive", PACKET_METHOD)
        .context("Cannot locate receive(Ljava/net/DatagramPacket;)V")?
        .code().context("Cannot access receive bytecode")?
        .resolve_structure(&class)?;
    let entry = receive.instructions.first().context("Empty receive method")?;
    let resume = receive.new_label();
    receive.instructions.insert_many_before(entry, [
        InsnNode::aload(0),
        InsnNode::get_field(DATAGRAM_SOCKET_ADAPTER.to_str()?, "dc", "Lsun/nio/ch/DatagramChannelImpl;"),
        InsnNode::aload(1),
        InsnNode::invoke_static(callback_class.as_str(), RECV_CALLBACK_NAME, RECV_CALLBACK_SIGNATURE),
        InsnNode::jump(Opcode::Ifeq, resume)?,
        InsnNode::Simple(Opcode::Return),
        InsnNode::Label(resume),
        InsnNode::Frame(Box::new(FrameNode::Same)),
    ])?;
    class.replace_method_code("receive", PACKET_METHOD, receive, &storage, Default::default())?;

    Ok(class.to_bytes()?)
}
