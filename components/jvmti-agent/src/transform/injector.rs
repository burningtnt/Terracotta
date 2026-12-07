use crate::transform::*;
use anyhow::{Context, bail};
use java_bytecode::{Attribute, AttributeBody, Instruction, Opcode, StackMapFrame, StackMapTableAttribute};
use std::assert_matches;
use std::ffi::CStr;

pub const DATAGRAM_SOCKET_ADAPTER: &CStr = c"sun/nio/ch/DatagramChannelImpl";

pub fn transform_datagram_socket_adapter(class_bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    let callback_class = callback_class_name();

    let mut class = java_bytecode::ClassFile::parse(class_bytes)?;
    let code_ref = class.constant_pool.intern_utf8("StackMapTable")?;

    let method_ref = class.constant_pool.intern_method(&callback_class, SEND_CALLBACK_NAME, SEND_CALLBACK_SIGNATURE, false)?;
    let instructions = &mut class
        .find_method_mut("send", "(Ljava/net/DatagramPacket;)V")
        .context("Cannot locate send(Ljava/net/DatagramPacket;)V")?
        .code_mut()
        .context("Cannot access instructions of send(Ljava/net/DatagramPacket;)V")?
        .instructions_mut()
        .context("Cannot decode instructions of send(Ljava/net/DatagramPacket;)V")?;
    instructions.insert_all(0, [
        Instruction::Local(Opcode::Aload, 1),
        Instruction::Local(Opcode::Aload, 2),
        Instruction::ConstantWide(Opcode::Invokestatic, method_ref)
    ])?;
    instructions.apply()?;

    let method_ref = class.constant_pool.intern_method(&callback_class, RECV_CALLBACK_NAME, RECV_CALLBACK_SIGNATURE, false)?;
    let dc_ref = class.constant_pool.intern_field(&callback_class, "dc", "Lsun/nio/ch/DatagramChannelImpl;")?;
    let codes = class
        .find_method_mut("receive", "(Ljava/net/DatagramPacket;)V")
        .context("Cannot locate receive(Ljava/nio/ByteBuffer;Ljava/net/SocketAddress;)I")?
        .code_mut()
        .context("Cannot access instructions of receive(Ljava/net/DatagramPacket;)V")?;

    let instructions = &mut codes
        .instructions_mut()
        .context("Cannot decode instructions of receive(Ljava/net/DatagramPacket;)V")?;
    let injection = [
        Instruction::Local(Opcode::Aload, 0),
        Instruction::ConstantWide(Opcode::Getfield, dc_ref),
        Instruction::Local(Opcode::Aload, 1),
        Instruction::ConstantWide(Opcode::Invokestatic, method_ref),
        Instruction::Branch(Opcode::Ifeq, 0),
        Instruction::None(Opcode::Return),
    ];
    let mut offsets = [4, injection.len()];
    assert_matches!(injection[offsets[0]], Instruction::Local(Opcode::Ifeq, _));
    unsafe { instructions.splice_unsafe(0..0, injection)?; }
    if !instructions.instructions_offsets(&mut offsets) {
        bail!("Cannot compute instruction offsets");
    }
    let offset = u8::try_from(offsets[1] - offsets[0])?;
    let Some(Instruction::Local(Opcode::Ifeq, v)) = instructions.get_mut(4) else { bail!("Cannot access instructions"); };
    *v = offset;
    instructions.apply()?;

    codes.max_stack = codes.max_stack.max(2);
    let frame_pc = u16::try_from(offsets[1])?;
    match codes.attributes.iter_mut().find(|v| matches!(v.body, AttributeBody::StackMapTable(_))) {
        Some(Attribute { body: AttributeBody::StackMapTable(table), .. }) => {
            table.insert_frame(frame_pc, StackMapFrame::Same { offset_delta: 0 })?;
        }
        Some(_) => bail!("Unexpected structure!"),
        None => {
            codes.attributes.push(Attribute {
                name_index: code_ref,
                body: AttributeBody::StackMapTable(StackMapTableAttribute { entries: vec![StackMapFrame::Same { offset_delta: 0 }] }),
            });
        }
    }

    Ok(class.to_bytes()?)
}