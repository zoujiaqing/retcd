// Upstream transport fixture for the original compatibility suite.
{
    let client_incoming = tonic::transport::server::TcpIncoming::new(client_listen, true, None)
        .map_err(|e| anyhow::anyhow!("listening on the client port {client_listen}: {e}"))?;

    // Standard gRPC health service. Mark every service we serve as
    // SERVING so service-mesh / k8s probes pass.
    let (health_reporter, health_service) = tonic_health::server::health_reporter();
    use fastetcd_proto::etcdserverpb::auth_server::AuthServer as PbAuthServer;
    use fastetcd_proto::etcdserverpb::cluster_server::ClusterServer as PbClusterServer;
    use fastetcd_proto::etcdserverpb::kv_server::KvServer as PbKvServer;
    use fastetcd_proto::etcdserverpb::lease_server::LeaseServer as PbLeaseServer;
    use fastetcd_proto::etcdserverpb::maintenance_server::MaintenanceServer as PbMaintServer;
    use fastetcd_proto::etcdserverpb::watch_server::WatchServer as PbWatchServer;
    // Every service, and the server ("") as a whole, follows /readyz.
    {
        use tonic::server::NamedService;
        fastetcd_server::health::spawn_grpc_health(
            health_state.clone(),
            health_reporter.clone(),
            vec![
                <PbKvServer<KvService> as NamedService>::NAME.to_string(),
                <PbClusterServer<ClusterService> as NamedService>::NAME.to_string(),
                <PbMaintServer<MaintenanceService> as NamedService>::NAME.to_string(),
                <PbWatchServer<WatchService> as NamedService>::NAME.to_string(),
                <PbLeaseServer<LeaseService> as NamedService>::NAME.to_string(),
                <PbAuthServer<AuthService> as NamedService>::NAME.to_string(),
            ],
        );
    }

    let decode_limit = args
        .max_request_bytes
        .map_or(4 * 1024 * 1024, |m| (m + GRPC_OVERHEAD_BYTES) as usize);
    {
        tokio::spawn(async move {
            tracing::info!(
                %client_listen,
                "serving KV / Cluster / Maintenance / Watch / Lease / Lock / Election / Auth / Health gRPC + HTTP /health"
            );
            let mut grpc_routes = tonic::service::Routes::builder();
            grpc_routes.add_service(health_service);
            // The largest gRPC message a client may send: etcd's
            // `--max-request-bytes` + its 512 KiB overhead, else tonic's
            // 4 MiB as before (#54).
            use tonic::service::interceptor::InterceptedService;
            let d = decode_limit;
            grpc_routes.add_service(InterceptedService::new(
                KvServer::new(kv).max_decoding_message_size(d),
                interceptor.clone(),
            ));
            grpc_routes.add_service(InterceptedService::new(
                ClusterServer::new(cluster).max_decoding_message_size(d),
                interceptor.clone(),
            ));
            grpc_routes.add_service(InterceptedService::new(
                MaintenanceServer::new(maintenance).max_decoding_message_size(d),
                interceptor.clone(),
            ));
            grpc_routes.add_service(InterceptedService::new(
                WatchServer::new(watch).max_decoding_message_size(d),
                interceptor.clone(),
            ));
            grpc_routes.add_service(InterceptedService::new(
                LeaseServer::new(lease).max_decoding_message_size(d),
                interceptor.clone(),
            ));
            grpc_routes.add_service(InterceptedService::new(
                fastetcd_proto::v3lockpb::lock_server::LockServer::new(lock).max_decoding_message_size(d),
                interceptor.clone(),
            ));
            grpc_routes.add_service(InterceptedService::new(
                fastetcd_proto::v3electionpb::election_server::ElectionServer::new(election)
                    .max_decoding_message_size(d),
                interceptor.clone(),
            ));
            grpc_routes.add_service(InterceptedService::new(
                FastetcdAdminServer::new(admin).max_decoding_message_size(d),
                interceptor,
            ));
            grpc_routes.add_service(AuthServer::new(auth).max_decoding_message_size(d));

            // Same port also answers etcd's plain-HTTP health probes
            // (load balancers / k8s httpGet probes already pointed
            // at :2379 for etcd don't need a second port for this).
            // tonic 0.12 routes are convertible to/from axum::Router,
            // so the gRPC routes and the HTTP routes below share one
            // `Service` served on the same listener.
            let mut app: axum::Router = grpc_routes
                .routes()
                .into_axum_router()
                .merge(fastetcd_server::health::router(health_state));
            if let Some(gw) = gateway {
                app = app.merge(fastetcd_server::gateway::router(gw));
            }
            let app = app
                .layer(axum::middleware::from_fn_with_state(
                    traffic,
                    fastetcd_server::traffic::grpc_middleware,
                ));

            let mut builder = Server::builder().accept_http1(true);
            if let Some(t) = tls_for_client {
                builder = builder.tls_config(t).expect("apply client TLS config");
            }
            builder
                .add_routes(tonic::service::Routes::from(app))
                .serve_with_incoming(client_incoming)
                .await.map_err(anyhow::Error::from)
        })
    }
}
