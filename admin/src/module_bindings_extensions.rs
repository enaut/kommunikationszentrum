use crate::module_bindings::jmap_delivery_actor_type::JmapDeliveryActor;

impl std::fmt::Display for JmapDeliveryActor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scheduled => write!(f, "scheduled"),
            Self::Admin => write!(f, "admin"),
        }
    }
}
