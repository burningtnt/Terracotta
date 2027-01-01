#[derive(Debug, Clone)]
pub struct Room {
    pub code: String,

    pub network_name: String,
    pub network_secret: String,
    #[allow(dead_code)]
    pub kind: RoomKind,
}

#[derive(Debug, Clone)]
pub enum RoomKind {
    Scaffolding
}

#[derive(Debug, Clone, Copy)]
pub enum ConnectionDifficulty {
    Unknown, Easiest, Simple, Medium, Tough
}
