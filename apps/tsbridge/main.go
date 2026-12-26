package main

import (
	"context"
	"flag"
	"fmt"
	"log"
	"net/http"
	"net/http/httputil"
	"net/url"
	"os"
	"os/signal"
	"strings"
	"syscall"

	"tailscale.com/tsnet"
)

func main() {
	targetRaw := flag.String("target", "http://127.0.0.1:8765", "Local HTTP target URL")
	hostname := flag.String("hostname", "forgedock-phone", "Tailscale node hostname")
	stateDir := flag.String("state", "/data/local/tmp/forgedock-addons/tsbridge-state", "tsnet state directory")
	authKey := flag.String("authkey", "", "Optional Tailscale auth key")
	funnel := flag.Bool("funnel", false, "Expose publicly via Tailscale Funnel (HTTPS 443)")
	flag.Parse()

	targetURL, err := url.Parse(*targetRaw)
	if err != nil {
		log.Fatalf("invalid target URL: %v", err)
	}

	s := &tsnet.Server{
		Hostname: *hostname,
		Dir:      *stateDir,
		AuthKey:  strings.TrimSpace(*authKey),
		Logf: func(format string, args ...any) {
			line := fmt.Sprintf(format, args...)
			if idx := strings.Index(line, "https://login.tailscale.com/"); idx >= 0 {
				rest := strings.Fields(line[idx:])
				if len(rest) > 0 {
					fmt.Printf("TSBRIDGE_LOGIN=%s\n", rest[0])
				}
			}
		},
	}
	defer s.Close()

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	st, err := s.Up(ctx)
	if err != nil {
		log.Fatalf("tsnet up failed: %v", err)
	}

	proxy := httputil.NewSingleHostReverseProxy(targetURL)
	srv := &http.Server{Handler: proxy}

	dnsName := strings.TrimSuffix(st.Self.DNSName, ".")
	if *funnel {
		l, err := s.ListenFunnel("tcp", ":443")
		if err != nil {
			log.Fatalf("ListenFunnel failed: %v", err)
		}
		fmt.Printf("TSBRIDGE_URL=https://%s\n", dnsName)
		go func() {
			<-ctx.Done()
			_ = srv.Close()
		}()
		if err := srv.Serve(l); err != nil && err != http.ErrServerClosed {
			log.Fatalf("serve error: %v", err)
		}
	} else {
		l, err := s.Listen("tcp", ":80")
		if err != nil {
			log.Fatalf("Listen failed: %v", err)
		}
		if dnsName != "" {
			fmt.Printf("TSBRIDGE_URL=http://%s\n", dnsName)
		} else if len(st.TailscaleIPs) > 0 {
			fmt.Printf("TSBRIDGE_URL=http://%s\n", st.TailscaleIPs[0].String())
		}
		go func() {
			<-ctx.Done()
			_ = srv.Close()
		}()
		if err := srv.Serve(l); err != nil && err != http.ErrServerClosed {
			log.Fatalf("serve error: %v", err)
		}
	}
}
