package ssh

import (
	"context"
	"crypto/ed25519"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"net"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"time"

	gossh "golang.org/x/crypto/ssh"

	"charm.land/bubbles/v2/key"
	"charm.land/bubbles/v2/spinner"
	"charm.land/bubbles/v2/viewport"
	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"charm.land/ssh"
	wish "charm.land/wish/v2"
	"charm.land/wish/v2/bubbletea"
	"charm.land/wish/v2/comment"
	"charm.land/wish/v2/elapsed"
	"charm.land/wish/v2/logging"
	"charm.land/wish/v2/scp"
	"github.com/centrifugal/centrifuge-go"
	"github.com/charmbracelet/log"
	"github.com/charmbracelet/melt"
	"github.com/developing-today/code/src/identity/auth"
	"github.com/developing-today/code/src/identity/cmd/command"
	ctx "github.com/developing-today/code/src/identity/cmd/context"
	d "github.com/developing-today/code/src/identity/cmd/do"
	icfg "github.com/developing-today/code/src/identity/cmd/ssh/configuration"
	"github.com/developing-today/code/src/identity/cmd/stream"
	"github.com/developing-today/code/src/identity/configuration"
	"github.com/developing-today/code/src/identity/observability"
	"github.com/developing-today/code/src/identity/web"
	"github.com/muesli/reflow/wordwrap"
	"github.com/muesli/reflow/wrap"
	"github.com/prometheus/client_golang/prometheus"
	"github.com/prometheus/client_golang/prometheus/promauto"
	"github.com/prometheus/client_golang/prometheus/promhttp"
	"github.com/samber/do/v2"
	"github.com/spf13/cobra"
)

func StartSshCmd(ctx context.Context, config *configuration.SshServerConfiguration) *cobra.Command {
	if ctx == nil {
		ctx = context.Background()
	}
	if config == nil {
		panic("config is nil")
	}
	return &cobra.Command{
		Use:     "ssh",
		Short:   "Starts only the ssh server",
		Run:     StartSshFromContext(ctx, config),
		Aliases: []string{"id", "i"},
	}
}

type SshService interface {
	Start()
	Shutdown() error
	HealthCheck() error
	IsSshService() bool
}

type SshServiceImpl struct {
	context      ctx.ContextService
	command      command.CommandService
	ctx          context.Context
	cancelFunc   context.CancelFunc
	config       icfg.SshServiceConfiguration
	streamClient StreamClientService
}

func MustGetSshServerConfigurationService(i do.Injector) icfg.SshServiceConfiguration {
	return d.MustInvokeAny[icfg.SshServiceConfiguration](i)
}

func NewSshService(i do.Injector) (SshService, error) {
	context := ctx.MustGetContextService(i)
	command := command.MustGetCommandService(i)
	config := MustGetSshServerConfigurationService(i)
	streamClient := MustGetStreamClientService(i)
	streamClient.Start()
	service := &SshServiceImpl{
		context:      context,
		command:      command,
		config:       config,
		streamClient: streamClient,
	}
	service.Start()
	return service, nil
}

func (is *SshServiceImpl) Start() {
	log.Info("Starting ssh server")
	if is.ctx != nil {
		panic("ctx is already set, ssh service is already running")
	}
	is.ctx, is.cancelFunc = context.WithCancel(is.context.Context())
	go StartSsh(is.streamClient, is.config.Configuration())(is.ctx)(is.command.GetCommand(), is.command.GetArgs())
}

func (is *SshServiceImpl) Shutdown() error {
	log.Info("Ssh service shutdown requested")
	if is.cancelFunc != nil && is.ctx.Err() == nil {
		log.Info("Ssh service stopping...")
		is.cancelFunc()
		is.context.Shutdown() // this service shuts down the parent context
		log.Info("Ssh service stopped")
	} else {
		log.Info("Ssh service already stopped")
	}
	return nil
}

func (is *SshServiceImpl) HealthCheck() error {
	// log.Info("Health check passed for SshService")
	return nil
}

func (is *SshServiceImpl) IsSshService() bool {
	return true
}

// runSshOnly starts only the SSH server (plus its stream-client
// dependency) and blocks until ctx is cancelled or the server receives a
// shutdown signal. It is a variable so tests can prove the leaf command
// enters the startup path without binding a port.
var runSshOnly = func(goctx context.Context, config *configuration.SshServerConfiguration, cmd *cobra.Command, args []string) {
	i := do.New()
	defer func() {
		if report := i.Shutdown(); report != nil {
			for service, err := range report.Errors {
				log.Error("Error shutting down", "service", service.Service, "error", err)
			}
		}
	}()
	d.Provide(i, ctx.NewContextService(goctx))
	d.Provide(i, icfg.NewSshServerConfigurationService(config))
	d.Provide(i, command.NewCommandService(cmd, args))
	d.Provide(i, stream.NewStreamService)
	d.Provide(i, NewStreamClientService)
	streamClient := MustGetStreamClientService(i)
	streamClient.Start()
	StartSsh(streamClient, config)(goctx)(cmd, args)
}

func StartSshFromContext(ctx context.Context, config *configuration.SshServerConfiguration) func(*cobra.Command, []string) {
	if ctx == nil {
		ctx = context.Background()
	}
	if config == nil {
		panic("config is nil")
	}
	return func(cmd *cobra.Command, args []string) {
		runSshOnly(ctx, config, cmd, args)
	}
}

// todo: move out of global scope
var KeyTypeCounter = promauto.NewCounterVec(prometheus.CounterOpts{
	Name: "wish_auth_by_type_total",
	Help: "The total number of authentications by type",
}, []string{"type"})

func authTypeCounterMiddleware(counter *prometheus.CounterVec) wish.Middleware {
	return func(sh ssh.Handler) ssh.Handler {
		return func(s ssh.Session) {
			if counter == nil {
				log.Error("counter is nil")
				return
			}
			if s == nil {
				log.Error("session is nil")
				return
			}
			switch conn := s.Context().Value("connection").(type) {
			case auth.Connection:
				log.Info("authMethod", "authMethod", *conn.AuthMethod)
				counter.WithLabelValues(*conn.AuthMethod).Inc()
			default:
				log.Error("invalid context for acquiring authMethod from connection from Context", "context", s.Context(), "connection", s.Context().Value("connection"))
			}
			sh(s)
		}
	}
}

func StartSsh(streamClient StreamClientService, config *configuration.SshServerConfiguration) func(context.Context) func(*cobra.Command, []string) {
	if config == nil {
		panic("config is nil")
	}
	return func(goctx context.Context) func(*cobra.Command, []string) {
		return func(cmd *cobra.Command, args []string) {
			log.Info("Starting ssh server")
			if goctx == nil {
				goctx = context.Background()
			}
			connections := auth.NewSafeConnectionMap()
			web.GoRunWebServer(goctx, connections, config)
			handler := scp.NewFileSystemHandler(configuration.ScpFileSystemDirPath)
			registry := prometheus.NewRegistry()

			s, err := wish.NewServer(
				wish.WithMiddleware(
					scp.Middleware(handler, handler),
					bubbletea.Middleware(TeaHandlerWithStream(streamClient)),
					comment.Middleware("Thanks, have a nice day!"),
					elapsed.Middleware(),
					authTypeCounterMiddleware(KeyTypeCounter),
					sshMetricsMiddleware(
						registry,
						prometheus.Labels{
							"app": "ssh",
						},
					),
					logging.Middleware(),
					observability.Middleware(connections),
				),
				wish.WithPasswordAuth(func(ctx ssh.Context, password string) bool {
					log.Info("Accepting password")
					return Connect(ctx, nil, &password, nil, connections)
				}),
				wish.WithKeyboardInteractiveAuth(func(ctx ssh.Context, challenge gossh.KeyboardInteractiveChallenge) bool {
					log.Info("Accepting keyboard interactive")
					return Connect(ctx, nil, nil, challenge, connections)
				}),
				wish.WithPublicKeyAuth(func(ctx ssh.Context, key ssh.PublicKey) bool {
					log.Info("Accepting public key", "publicKeyType", key.Type(), "publicKeyString", base64.StdEncoding.EncodeToString(key.Marshal()))
					return Connect(ctx, key, nil, nil, connections)
				}),
				wish.WithBannerHandler(Banner(config)),
				wish.WithAddress(fmt.Sprintf("%s:%d", config.Configuration.String("identity.server.host"), config.Configuration.Int("identity.server.ssh.port"))),
				wish.WithHostKeyPath(configuration.HostKeyPath),
			)
			if err != nil {
				log.Error("could not start server", "error", err)
				return
			}

			metrics := newMetricsServer(
				"localhost:9222",
				promhttp.InstrumentMetricHandler(
					registry, promhttp.HandlerFor(registry, promhttp.HandlerOpts{}),
				),
			)

			done := make(chan os.Signal, 1)
			go func() {
				log.Info("Starting ssh server", "identity.server.host", config.Configuration.String("identity.server.host"), "identity.server.ssh.port", config.Configuration.Int("identity.server.ssh.port"), "address", fmt.Sprintf("%s:%d", config.Configuration.String("identity.server.host"), config.Configuration.Int("identity.server.ssh.port")))
				if err := s.ListenAndServe(); err != nil && !errors.Is(err, ssh.ErrServerClosed) {
					log.Error("could not start server", "error", err)
					done <- os.Interrupt
				}
			}()
			go func() {
				log.Info("Starting metrics server", "address", "localhost:9222")
				if err = metrics.ListenAndServe(); err != nil {
					log.Fatal("Fail to start metrics server", "error", err)
					done <- os.Interrupt
				}
			}()

			go func() {
				select {
				case <-goctx.Done():
					done <- os.Interrupt
				case <-done:
				}
			}()

			signal.Notify(done, os.Interrupt, syscall.SIGINT, syscall.SIGTERM)
			<-done
			log.Info("Done signal received, shutting down ssh server and metrics server.")
			ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
			defer cancel()
			log.Info("Shutting down ssh server", "identity.server.host", config.Configuration.String("identity.server.host"), "identity.server.ssh.port", config.Configuration.Int("identity.server.ssh.port"), "address", fmt.Sprintf("%s:%d", config.Configuration.String("identity.server.host"), config.Configuration.Int("identity.server.ssh.port")))
			if err := s.Shutdown(ctx); err != nil && !errors.Is(err, ssh.ErrServerClosed) {
				log.Error("could not stop server", "error", err)
			}
			log.Info("Stopping metrics server", "address", "localhost:9222")
			if err := metrics.Shutdown(ctx); err != nil && !errors.Is(err, ssh.ErrServerClosed) {
				log.Error("could not stop metrics server", "error", err)
			}
			log.Info("Stopped ssh and metrics servers", "time", time.Now())
		}
	}
}

type errMsg error

type modelMode int

const (
	loadingMode modelMode = iota
	normalMode
	boxerMode
)

type model struct {
	mode                 modelMode
	ready                bool
	viewport             viewport.Model
	spinner              spinner.Model
	quitting             bool
	err                  error
	term                 string
	width                int
	height               int
	meltedPrivateKeySeed string
	choices              []string
	cursor               int
	selected             map[int]struct{}
	models               map[string]tea.Model
	layout               map[string]string
	changes              int
	charmId              string
	publicKeyAuthorized  string
	loadDuration         time.Duration
	initDateTime         time.Time
	loadInitDateTime     time.Time
	boxer                *BoxerModel
	streamClient         StreamClientService
}

func (m model) chatModel() tea.Model {
	sub, err := m.streamClient.Subscribe("chat")
	if err != nil {
		log.Error("Error subscribing to chat", "error", err)
		return nil
	}
	sub.Subscription.OnPublication(func(e centrifuge.PublicationEvent) {
		log.Info("Publication from server-side channel in model", "channel", sub.Subscription.Channel, "data", string(e.Data))
	})
	sub.Subscription.OnSubscribed(func(e centrifuge.SubscribedEvent) {
		log.Info("Subscribed on channel in model", "channel", sub.Subscription.Channel, "wasRecovering", e.WasRecovering, "recovered", e.Recovered)
	})
	log.Info("Subscription created", "channel", sub.Subscription.Channel)
	log.Info("Publishing to chat", "channel", sub.Subscription.Channel, "data", "hello1")
	result, err := sub.Subscription.Publish(context.Background(), []byte("hello1"))
	log.Info("Publish result", "result", result, "error", err, "channel", sub.Subscription.Channel, "data", "hello1")
	log.Info("Publishing to chat", "channel", sub.Subscription.Channel, "data", "hello2")
	result, err = sub.Subscription.Publish(context.Background(), []byte("hello2"))
	log.Info("Publish result", "result", result, "error", err, "channel", sub.Subscription.Channel, "data", "hello2")
	log.Info("Publishing to chat", "channel", sub.Subscription.Channel, "data", "hello3")
	result, err = sub.Subscription.Publish(context.Background(), []byte("hello3"))
	log.Info("Publish result", "result", result, "error", err, "channel", sub.Subscription.Channel, "data", "hello3")
	log.Info("Creating chat model", "sub", sub)
	model := NewChatModel(sub)
	log.Info("Chat model created", "model", model)
	m.models["chat"] = model
	return model
}

func NewChatModel(sub StreamSubscription) tea.Model {

	sub.Subscription.Publish(context.Background(), []byte("hello"))
	return stringer("hello")
}

var quitKeys = key.NewBinding(
	key.WithKeys("q", "esc", "ctrl+c"),
	key.WithHelp("", "press q to quit"),
)

func (m model) Init() tea.Cmd {
	return m.spinner.Tick
}

const UseHighPerformanceRenderer = false

var (
	TitleStyle = func() lipgloss.Style {
		b := lipgloss.RoundedBorder()
		b.Right = "├"
		return lipgloss.NewStyle().BorderStyle(b).Padding(0, 1)
	}()

	InfoStyle = func() lipgloss.Style {
		b := lipgloss.RoundedBorder()
		b.Left = "┤"
		return TitleStyle.Copy().BorderStyle(b)
	}()
)

func (m model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	switch m.mode {
	case normalMode:
		return m.updateNormal(msg)
	case loadingMode:
		return m.updateLoading(msg)
	case boxerMode:
		return m.updateBoxer(msg)
	default:
		panic("unknown mode")
	}
}

func (m model) updateBoxer(msg tea.Msg) (tea.Model, tea.Cmd) {
	if m.boxer == nil {
		log.Info("No boxer model, creating new boxer model")
		m.changes = 0
		return m.NewBoxerModel(msg)
	}
	if m.changes > 0 {
		log.Info("Changes detected", "changes", m.changes)
		m.changes = 0
		return m.NewBoxerModel(msg)
	}
	log.Info("Updating boxer model, no changes detected")
	return m.boxer.Update(msg)
}

func (m model) updateNormal(msg tea.Msg) (tea.Model, tea.Cmd) {
	var (
		cmd  tea.Cmd
		cmds []tea.Cmd
	)
	switch msg := msg.(type) {

	case tea.KeyPressMsg:
		if key.Matches(msg, quitKeys) {
			m.quitting = true
			return m, tea.Quit
		}

		switch msg.String() {
		case "w", "k":
			if m.cursor > 0 {
				m.cursor--
			}
		case "s", "j":
			if m.cursor < len(m.choices)-1 {
				m.cursor++
			}
		case "enter", " ":
			m.changes++
			_, ok := m.selected[m.cursor]
			if ok {
				delete(m.selected, m.cursor)
			} else {
				m.selected[m.cursor] = struct{}{}
			}
		case "tab", "#":
			m.mode = boxerMode
			return m.updateBoxer(nil)
		}
	case tea.WindowSizeMsg:
		m.height = msg.Height
		m.width = msg.Width
		if !m.ready {
			m.viewport = viewport.New(viewport.WithWidth(msg.Width), viewport.WithHeight(msg.Height))
			m.viewport.KeyMap.Down.SetKeys("down")
			m.viewport.KeyMap.Up.SetKeys("up")
			m.ready = true
		} else {
			m.viewport.SetWidth(msg.Width)
			m.viewport.SetHeight(msg.Height)
		}
	case errMsg:
		m.err = msg
	default:
		m.spinner, cmd = m.spinner.Update(msg)
	}
	var cmdV tea.Cmd
	m.viewport, cmdV = m.viewport.Update(msg)

	s := "Which room?\n\n"
	for i, choice := range m.choices {
		cursor := " "
		if m.cursor == i {
			cursor = ">"
		}

		checked := " "
		if _, ok := m.selected[i]; ok {
			checked = "x"
		}

		s += fmt.Sprintf("%s [%s] %s\n", cursor, checked, choice)
	}
	s += "\n"
	s += "Your term is %s\n"
	s += "Your window size is x: %d y: %d\n"
	s = fmt.Sprintf(s, m.term, m.width, m.height)
	charmIdText := "Your charm id: %s\n"
	s += fmt.Sprintf(charmIdText, m.charmId)

	if m.meltedPrivateKeySeed != "" {
		smelted := "Your private key seed is melted:\n\n%s\n\n"
		s += fmt.Sprintf(smelted, m.meltedPrivateKeySeed)
	} else {
		authorizedPublicKeyText := "Your authorized public key is:\n\n%s\n\n"
		s += fmt.Sprintf(authorizedPublicKeyText, m.publicKeyAuthorized)
	}

	if m.err != nil {
		return m, tea.Quit
	}

	s += fmt.Sprintf("\n   %s Loading forever... %s\n\n", m.spinner.View(), quitKeys.Help().Desc)

	var wrapAt int
	maxWrapMargin := 24
	leastWrapColumnWithMargin := 24
	mostWrapColumnBeforeMaxWrapMargin := 228

	if m.width < leastWrapColumnWithMargin {
		wrapAt = m.width
		s = wrap.String(s, wrapAt)
	} else {
		var wrapAt int
		if m.width <= mostWrapColumnBeforeMaxWrapMargin {
			wrapAt = m.width - int(1+((m.width-(leastWrapColumnWithMargin+1))*maxWrapMargin)/(mostWrapColumnBeforeMaxWrapMargin-(leastWrapColumnWithMargin+1)))
		} else {
			wrapAt = m.width - (maxWrapMargin + 1)
		}
		s = wordwrap.String(s, wrapAt)
	}
	s = wrap.String(s, m.width)
	if m.quitting {
		return m, tea.Quit
	}
	m.viewport.SetContent(s)

	return m, tea.Batch(append(cmds, cmd, cmdV)...)
}

func (m model) updateLoading(msg tea.Msg) (tea.Model, tea.Cmd) {
	switch msg := msg.(type) {
	case tea.KeyPressMsg:
		if key.Matches(msg, quitKeys) {
			m.quitting = true
			return m, tea.Quit
		}
	case tea.WindowSizeMsg:
		m.height = msg.Height
		m.width = msg.Width
		if !m.ready {
			m.viewport = viewport.New(viewport.WithWidth(msg.Width), viewport.WithHeight(msg.Height))
			m.viewport.KeyMap.Down.SetKeys("down")
			m.viewport.KeyMap.Up.SetKeys("up")
			m.ready = true
		} else {
			m.viewport.SetWidth(msg.Width)
			m.viewport.SetHeight(msg.Height)
		}
	case errMsg:
		m.err = msg
	default:
		m.spinner, _ = m.spinner.Update(msg)
	}
	m.viewport.SetContent(fmt.Sprintf("   %s Loading... %s\n\n", m.spinner.View(), quitKeys.Help().Desc))
	if m.loadInitDateTime.Add(m.loadDuration).Before(time.Now()) {
		m.mode = normalMode
	}
	return m, m.spinner.Tick
}

func (m model) View() tea.View {
	v := tea.NewView(m.viewport.View())
	v.AltScreen = true
	return v
}

func TeaHandlerWithStream(streamClient StreamClientService) func(ssh.Session) (tea.Model, []tea.ProgramOption) {
	return func(s ssh.Session) (tea.Model, []tea.ProgramOption) {
		pty, _, active := s.Pty()
		if !active {
			wish.Fatalln(s, "no active terminal, skipping")
			return nil, nil
		}
		sp := spinner.New()
		sp.Spinner = spinner.Dot
		sp.Style = lipgloss.NewStyle().Foreground(lipgloss.Color("205"))
		meltedPrivateKeySeed := s.Context().Permissions().Extensions["private-key-seed-melted"]
		dt := time.Now()
		m := model{
			mode:                 loadingMode,
			loadDuration:         200 * time.Millisecond,
			loadInitDateTime:     dt,
			initDateTime:         dt,
			spinner:              sp,
			quitting:             false,
			err:                  nil,
			term:                 pty.Term,
			width:                pty.Window.Width,
			height:               pty.Window.Height,
			meltedPrivateKeySeed: meltedPrivateKeySeed,
			choices:              []string{"Upload", "Game", "Chat"},
			selected:             make(map[int]struct{}),
			models:               make(map[string]tea.Model),
			layout:               make(map[string]string),
			charmId:              s.Context().Permissions().Extensions["charm-id"],
			publicKeyAuthorized:  s.Context().Permissions().Extensions["charm-public-key"],
			streamClient:         streamClient,
		}
		m.selected[2] = struct{}{}
		m.layout[leftAddr] = m.choices[0]
		m.layout[middleAddr] = m.choices[1]
		m.layout[rightAddr] = m.choices[2]
		log.Info("Starting tea handler", "charmId", m.charmId, "term", m.term, "width", m.width, "height", m.height)
		return m, []tea.ProgramOption{}
	}
}
func GetSelected(m *model) []string {
	var selected []string
	for i := range m.choices {
		if _, ok := m.selected[i]; ok {
			selected = append(selected, m.choices[i])
		}
	}
	return selected
}

func Banner(config *configuration.SshServerConfiguration) func(ctx ssh.Context) string {
	return func(ctx ssh.Context) string {
		/*
						todo: clean this up,
						make a middleware huh? to get tos accepted,
						tos version in database put tos signatures in db,
						select tos from db cache on launch
						use tosService for both banner and huh form middleware,
						allowed license types / select-box
						license type in db
						license compatibility

						---
						Make sure to read https://makertube.net/about/instance/team before requesting an account.

			We expect users on MakerTube to adhere to the following rules:

			    Only content may be uploaded that was created by the user and the user is the owner of the copyright.
			    No content condoning or advocating for the oppression of members of marginalized groups, or general discrimination of groups based on characteristics like gender, race, disabilities, nationality, education, religion etc.
			    No harassment, stalking, mobbing, dead-naming, misgendering, contacting users who have made it clear they do not wish to be contacted.
			    No videos containing violence, sexually explicit content, death or abuse in whatever form.
			    Obviously: no content that is illegal in Germany, no actions intended to damage this instance (performance, reputation, security).
			    No right or alt-right bullshit, Nazi content or conspiracy narratives.
			    No automated accounts (unless approved by the moderators).
			    Please respect common sense in terms of the usage of the platform, size and amount of videos that you upload. This helps to keep the instance accessible for others as well.

			Breaking these rules can get you kicked off the instance instantly without prior warning.

			Please report behavior that bothers you or breaks the rules. Use the report function for specific content that undermines the rules.

			Clarification: Videos marked as Public can be seen by everyone. If you don’t like that please mark them as Private.

			Privacy

			The following user-related data is stored to ensure the operation of the system:

			    Username
			    Password
			    E-Mail address
			    IP address
			    Video data
			    Channels
			    Watch history (enabled by default)
			    Playlists
			    Subscriptions and followers
			    Comments
			    Live chat messages

			Watching videos on the instance may reveal your IP address to others because of the nature of the service (P2P).

			# CC BY-SA, or Creative Commons Attribution-ShareAlike, is a Creative Commons license that allows others to distribute, remix, adapt, and build upon your work, even commercially, as long as they credit you and license their new creations under the identical terms. It's essentially a "copyleft" license, meaning that adaptations must be shared under the same license
			# https://makertube.net/signup accessed by Drewry Pope at 2025-07-12
			The rules are licensed under CC-BY-SA by makertube.net
			The rules are licensed under CC-BY-SA by developing.today LLC & contributors to the project.

			Why do you want to join MakerTube?
			I am at least 16 years old and agree to the Terms of MakerTube

						---
		*/
		return `
Welcome to the ssh server! ("The Service")

By using The Service, you agree to all of the following terms and conditions.

The user expressly understands and agrees that developing.today LLC, the operator of The Service, shall not be liable, in law or in equity, to them or to any third party for any direct, indirect, incidental, lost profits, special, consequential, punitive or exemplary damages.

EACH PARTY MAKES NO WARRANTIES, EXPRESS, IMPLIED OR OTHERWISE, REGARDING ACCURACY, COMPLETENESS OR PERFORMANCE.

THE SERVICE AND ANY RELATED SERVICES ARE PROVIDED ON AN "AS IS" AND "AS AVAILABLE" BASIS, WITHOUT WARRANTY OF ANY KIND, WHETHER WRITTEN OR ORAL, EXPRESS OR IMPLIED.

TO THE FULL EXTENT PERMISSIBLE BY LAW, DEVELOPING.TODAY LLC WILL NOT BE LIABLE FOR ANY DAMAGES OF ANY KIND ARISING FROM THE USE OF ANY DEVELOPING.TODAY LLC SERVICE, OR FROM ANY INFORMATION, CONTENT, MATERIALS, PRODUCTS (INCLUDING SOFTWARE) OR OTHER SERVICES INCLUDED ON OR OTHERWISE MADE AVAILABLE TO YOU THROUGH ANY DEVELOPING.TODAY LLC SERVICE, INCLUDING, BUT NOT LIMITED TO DIRECT, INDIRECT, INCIDENTAL, PUNITIVE, AND CONSEQUENTIAL DAMAGES, UNLESS OTHERWISE SPECIFIED IN WRITING.

TO THE MAXIMUM EXTENT ALLOWED BY LAW, DEVELOPING.TODAY LLC DISCLAIMS ALL WARRANTIES AND REPRESENTATIONS OF ANY KIND, INCLUDING WITHOUT LIMITATION THE IMPLIED WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE, AND NONINFRINGEMENT, WHETHER EXPRESS, IMPLIED, OR STATUTORY. DEVELOPING.TODAY LLC PROVIDES NO GUARANTEES THAT THE SERVICES OR NETWORK WILL FUNCTION WITHOUT INTERRUPTION OR ERRORS AND PROVIDES THE NETWORK, SERVICES, AND ANY RELATED CONTENT OR PRODUCTS SUBJECT TO THESE PUBLIC NETWORK TERMS ON AN “AS IS” BASIS.

By submitting your content (all information you transmit to any developing.today LLC service) ("Your Content") you hereby grant to developing.today LLC an irrevocable, perpetual, royalty-free, worldwide right and license (with right to sublicense) to use, distribute, reproduce, create derivate works of, perform and display Your Content, in whole or part, on or off the any developing.today LLC service for any purpose, commercial or otherwise without acknowledgment, consent or monetary or other compensation to you.

You hereby represent and warrant that:
- Your Content is an original work created by you
- You have all the rights and consents in and to Your Content necessary to grant the above license
- Your Content does not violate any privacy, publicity or any other applicable laws or regulations
- You understand and agree that developing.today LLC may use any information provided on this form or information available that is associated with your developing.today LLC account to contact you about Your Content.
- You agree that developing.today LLC has no obligation to exercise or exploit the above license.

If you do not agree to all of the above terms and conditions, then you may not use The Service and must disconnect immediately.

` + fmt.Sprintf("You are using the ssh server at %s:%d\n", config.Configuration.String("identity.server.host"), config.Configuration.Int("identity.server.ssh.port")) + `
` + fmt.Sprintf("You are connecting from %s\n", ctx.RemoteAddr().String()) + `
` + fmt.Sprintf("You are connecting from-with %s\n", ctx.RemoteAddr().Network()) + `
` + fmt.Sprintf("You are connecting to %s\n", ctx.LocalAddr().String()) + `
` + fmt.Sprintf("You are connecting to-with %s\n", ctx.LocalAddr().Network()) + `
` + fmt.Sprintf("Your server version is %s\n", ctx.ServerVersion()) + `
` + fmt.Sprintf("Your client version is %s\n", ctx.ClientVersion()) + `
` + fmt.Sprintf("Your session id is %s\n", ctx.SessionID()) + `
` + fmt.Sprintf("You are connecting with user %s\n", ctx.User())
	}
}

type Challenge struct {
	Name        string
	Instruction string
	Questions   []Question
}

type Question struct {
	Question   string
	Answer     string
	HideAnswer bool
}

func (c Challenge) ExecuteMutable(challenge gossh.KeyboardInteractiveChallenge) ([]string, error) {
	var questions []string
	var showAnswers []bool
	for _, question := range c.Questions {
		questions = append(questions, question.Question)
		showAnswers = append(showAnswers, !question.HideAnswer)
	}
	answers, err := challenge(c.Name, c.Instruction, questions, showAnswers)
	if err != nil {
		return nil, err
	}
	for i, answer := range answers {
		c.Questions[i].Answer = answer
	}
	return answers, nil
}

func Connect(ctx ssh.Context, key ssh.PublicKey, password *string, challenge gossh.KeyboardInteractiveChallenge, connections *auth.SafeConnectionMap) bool {
	status := "open"
	app := "ssh"
	connectionType := "ssh"
	user := ctx.User()
	var authMethod string

	if key != nil {
		authMethod = "public-key"
	} else if password != nil {
		authMethod = "password"
	} else if challenge != nil {
		authMethod = "keyboard-interactive"
	} else {
		log.Error("No authentication method provided")
		return false
	}

	if ctx.Permissions().Extensions == nil {
		ctx.Permissions().Extensions = make(map[string]string)
	}

	var interactive *string

	if challenge != nil {
		c := Challenge{
			Name:        "Room Challenge:",
			Instruction: "Select your room and enter the password if required.",
			Questions: []Question{
				{
					Question: "What is the room? ",
					Answer:   "",
				},
				{
					Question:   "What is the password? (leave blank if none, password is sometimes required. Passwords are insecure, passwords may be visible to others.) ",
					Answer:     "",
					HideAnswer: true,
				},
			},
		}
		_, err := c.ExecuteMutable(challenge)
		if err != nil {
			log.Error("Failed to get keyboard interactive response", "error", err)
			return false
		}
		ctx.Permissions().Extensions["room"] = c.Questions[0].Answer
		password = &c.Questions[1].Answer

		challengesJson, err := json.Marshal(c)
		if err != nil {
			log.Error("Failed to marshal challenges", "error", err)
			return false
		}
		interactiveStr := string(challengesJson)
		interactive = &interactiveStr

		log.Info("Accepting keyboard interactive")
	}

	var passwordLength *int64
	var passwordHash *string
	var passwordHashType *string
	var passwordSha256 []byte
	var passwordSha256Str string

	if password != nil {
		log.Info("Accepting password")
		passwordLength = new(int64)
		*passwordLength = int64(len(*password))
		hasher := sha256.New()
		hasher.Write([]byte(*password))
		passwordSha256 = hasher.Sum(nil)
		passwordSha256Str = base64.StdEncoding.EncodeToString(passwordSha256)
		passwordHash = &passwordSha256Str

		passwordHashTypeStr := "sha256"
		passwordHashType = &passwordHashTypeStr
	}

	var publicKey *string
	var publicKeyType string

	if key != nil {
		log.Info("Accepting public key", "publicKeyType", key.Type(), "publicKeyString", base64.StdEncoding.EncodeToString(key.Marshal()))
		publicKeyStr := base64.StdEncoding.EncodeToString(key.Marshal())
		publicKey = &publicKeyStr
		publicKeyType = key.Type()
		ctx.Permissions().Extensions["public-key"] = *publicKey
		ctx.Permissions().Extensions["public-key-type"] = publicKeyType
	}
	var textKeyId *int64
	var hashKeyId *int64
	var ed25519PrivateKey ed25519.PrivateKey
	var ed25519PublicKey ed25519.PublicKey
	var privateKeyId *int64

	if publicKey == nil {
		log.Info("No public key provided, gathering one")
		if password == nil || passwordLength == nil || passwordHash == nil || passwordHashType == nil || passwordSha256 == nil {
			log.Error("No public key or password provided")
			return false
		}

		if interactive != nil {
			publicKeyStr, err := auth.GetPublicKeyFromText(passwordSha256Str, "%")
			if err != nil {
				log.Info("Failed to get public key from text", "error", err)
			} else {
				log.Info("Got public key from text", "publicKeyStr", publicKeyStr)
				if publicKeyStr != "" {
					out, comment, options, rest, err := gossh.ParseAuthorizedKey([]byte(publicKeyStr))
					if err != nil {
						log.Error("Failed to parse public key", "error", err)
						return false
					}
					log.Info("Parsed public key", "out", out, "comment", comment, "options", options, "rest", rest)
					publicKey = &publicKeyStr
					publicKeyType = out.Type()

					key = out
					log.Info("Gathered public key", "publicKey", publicKeyStr)
					ctx.Permissions().Extensions["public-key-type"] = publicKeyType
					ctx.Permissions().Extensions["public-key-authorized"] = publicKeyStr
					log.Info("Setting permissions extensions", "public-key-type", publicKeyType, "public-key-authorized", publicKeyStr, "public-key", publicKeyStr, "public-key-type", publicKeyType)
				}
			}
		} else {
			publicKeyStr, err := auth.GetPublicKeyFromHash(passwordSha256Str, "%")
			if err != nil {
				log.Info("Failed to get public key from hash", "error", err)
			} else {
				log.Info("Got public key from hash", "publicKeyStr", publicKeyStr)
				if publicKeyStr != "" {
					out, comment, options, rest, err := gossh.ParseAuthorizedKey([]byte(publicKeyStr))
					if err != nil {
						log.Error("Failed to parse public key", "error", err)
						return false
					}
					log.Info("Parsed public key", "out", out, "comment", comment, "options", options, "rest", rest)
					publicKey = &publicKeyStr
					publicKeyType = out.Type()

					key = out
					log.Info("Gathered public key", "publicKey", publicKeyStr)
					ctx.Permissions().Extensions["public-key-type"] = publicKeyType
					ctx.Permissions().Extensions["public-key-authorized"] = publicKeyStr
					log.Info("Setting permissions extensions", "public-key-type", publicKeyType, "public-key-authorized", publicKeyStr, "public-key", publicKeyStr, "public-key-type", publicKeyType)
				}
			}
		}
		if key == nil {
			log.Info("No public key found, generating one")
			if interactive != nil {
				ed25519PrivateKey = ed25519.NewKeyFromSeed(passwordSha256)
				ed25519PublicKey = ed25519PrivateKey.Public().(ed25519.PublicKey)
			} else {
				var err error
				ed25519PublicKey, ed25519PrivateKey, err = ed25519.GenerateKey(nil)
				if err != nil {
					log.Error("Failed to generate private key", "error", err)
					return false
				}
			}
			log.Info("Generated private key")

			privateKeyIdi, err := auth.InsertPrivateKey(ed25519PrivateKey)
			if err != nil {
				log.Error("Failed to insert private key", "error", err)
				return false
			}
			privateKeyId = &privateKeyIdi

			log.Info("Generated public key", "pk", ed25519PublicKey, "pkLen", len(ed25519PublicKey), "pkStr", base64.StdEncoding.EncodeToString(ed25519PublicKey), "privateKeyId", *privateKeyId)
			ctx.Permissions().Extensions["private-key-seed"] = base64.StdEncoding.EncodeToString(ed25519PrivateKey.Seed())
			ctx.Permissions().Extensions["private-key"] = base64.StdEncoding.EncodeToString(ed25519PrivateKey)
			ctx.Permissions().Extensions["private-key-type"] = "ed25519"
			ctx.Permissions().Extensions["public-key"] = base64.StdEncoding.EncodeToString(ed25519PublicKey)
			ctx.Permissions().Extensions["public-key-type"] = "ed25519"

			sshPubKey, err := gossh.NewPublicKey(ed25519PublicKey)
			if err != nil {
				log.Fatal("Failed to create SSH public key", err)
			}

			if interactive != nil {
				textKeyIdi, err := auth.InsertTextPublicKey(passwordSha256Str, "sha256", sshPubKey)
				if err != nil {
					log.Error("Failed to insert text public key", "error", err)
					return false
				}
				textKeyId = &textKeyIdi
				log.Info("Inserted text public key", "textKeyId", *textKeyId)
			} else {
				hashKeyIdi, err := auth.InsertHashPublicKey(passwordSha256Str, "sha256", sshPubKey)
				if err != nil {
					log.Error("Failed to insert hash public key", "error", err)
					return false
				}
				hashKeyId = &hashKeyIdi
				log.Info("Inserted hash public key", "hashKeyId", *hashKeyId)
			}

			authorizedKey := gossh.MarshalAuthorizedKey(sshPubKey)
			authKey := string(authorizedKey)
			log.Info("Generated public key", "authKey", authKey, "authorizedKey", authorizedKey, "sshPubKey", sshPubKey, "sshPubKeyStr", string(sshPubKey.Marshal()))
			ctx.Permissions().Extensions["public-key-authorized"] = authKey

			publicKeyStr := base64.StdEncoding.EncodeToString(authorizedKey)
			log.Info("Generated public key", "publicKeyStr", publicKeyStr)

			publicKey = &publicKeyStr
			publicKeyType = "ed25519"
			log.Info("Generated public key", "publicKey", *publicKey)
			parts := strings.Fields(string(authorizedKey))
			if len(parts) < 2 {
				log.Fatal("Invalid public key format")
			}
			keyData, err := base64.StdEncoding.DecodeString(parts[1])
			if err != nil {
				log.Fatal("Failed to decode base64 public key", err)
			}
			log.Info("Generated public key, preparing", "keyData", keyData, "keyDataLen", len(keyData), "parts", parts, "publicKey", *publicKey)

			out, comment, options, rest, err := gossh.ParseAuthorizedKey(authorizedKey)
			if err != nil {
				log.Fatal("Failed to parse public key", "error", err)
			}
			log.Info("Parsed public key", "out", out, "comment", comment, "options", options, "rest", rest)
			key = out
			log.Info("Generated public key", "publicKey", publicKeyStr)
			ctx.Permissions().Extensions["public-key"] = *publicKey
			ctx.Permissions().Extensions["public-key-type"] = publicKeyType
			pkMelted, err := melt.ToMnemonic(&ed25519PrivateKey)
			if err != nil {
				log.Error("Failed to melt private key", "error", err)
				return false
			}
			ctx.Permissions().Extensions["private-key-seed-melted"] = pkMelted
			log.Info("Melted private key")
		}
	} else {
		log.Info("Public key provided", "publicKey", *publicKey, "key", key, "keyType", key.Type(), "keyMarshal", key.Marshal(), "keyMarshalLen", len(key.Marshal()))
	}

	if publicKey == nil {
		log.Error("No public key provided")
		return false
	}

	authorizedKey := gossh.MarshalAuthorizedKey(key)
	log.Info("Public key used", "publicKey", authorizedKey)

	serverVersion := ctx.ServerVersion()
	clientVersion := ctx.ClientVersion()
	sessionHash := ctx.SessionID()
	permissionsCriticalOptionsJson, err := json.Marshal(ctx.Permissions().CriticalOptions)
	if err != nil {
		log.Error("Failed to marshal critical options", "error", err)
		return false
	}
	permissionsCriticalOptions := string(permissionsCriticalOptionsJson)
	host := ctx.LocalAddr().String()
	port := int64(ctx.LocalAddr().(*net.TCPAddr).Port)
	remoteAddr := ctx.RemoteAddr().String()
	remoteAddrNetwork := ctx.RemoteAddr().Network()
	openedAt := time.Now()
	pty := ""
	protocol := "ssh"
	permissionsExtensions := ""
	admin := ""
	query := ""
	commands := ""
	comments := ""
	history := ""

	log.Info("Connection opened", "openedAt", openedAt, "remoteAddr", remoteAddr, "remoteAddrNetwork", remoteAddrNetwork, "host", host, "port", port, "serverVersion", serverVersion, "clientVersion", clientVersion, "sessionHash", sessionHash, "permissionsCriticalOptions", permissionsCriticalOptions)

	interactiveStr := ""
	if interactive != nil {
		interactiveStr = *interactive
	}

	connection := auth.Connection{
		Status:                     &status,
		Name:                       &user,
		Description:                &user,
		App:                        &app,
		AuthMethod:                 &authMethod,
		Type:                       &connectionType,
		Username:                   &user,
		PublicKey:                  publicKey,
		ServerVersion:              &serverVersion,
		ClientVersion:              &clientVersion,
		SessionHash:                &sessionHash,
		PermissionsCriticalOptions: &permissionsCriticalOptions,
		PermissionsExtensions:      &permissionsExtensions,
		Host:                       &host,
		Port:                       port,
		Pty:                        &pty,
		Protocol:                   &protocol,
		RemoteAddr:                 &remoteAddr,
		RemoteAddrNetwork:          &remoteAddrNetwork,
		OpenedAt:                   &openedAt,
		Interactive:                &interactiveStr,
		PasswordLength:             passwordLength,
		PasswordHash:               passwordHash,
		PasswordHashType:           passwordHashType,
		Admin:                      &admin,
		Query:                      &query,
		Commands:                   &commands,
		Comments:                   &comments,
		History:                    &history,
	}

	log.Info("Inserting connection", "authMethod", authMethod)
	connectionID, err := connection.Insert()

	if err != nil {
		log.Error("Failed to insert connection", "error", err, "connectionID", connection.ConnectionID)
		return false
	}
	log.Info("Inserted connection", "connectionID", connectionID, "authMethod", authMethod)
	ctx.Permissions().Extensions["connection-id"] = *connectionID

	permissionsExtensionsJson, err := json.Marshal(ctx.Permissions().Extensions)
	if err != nil {
		log.Error("Failed to marshal extensions", "error", err, "connectionID", connection.ConnectionID)
		return false
	}
	log.Info("Setting permissions extensions", "extensionCount", len(ctx.Permissions().Extensions), "connectionID", connection.ConnectionID)
	connection.SetPermissionsExtensions(string(permissionsExtensionsJson))

	log.Info("Checking public key", "publicKey", *publicKey, "connectionID", connection.ConnectionID)
	result, err := auth.CheckPublicKey(ctx, key)

	log.Info("Checked public key", "result", result, "error", err, "connectionID", connection.ConnectionID)
	if err != nil {
		var userID int64
		userID, err = auth.InsertUser(ctx)
		if err != nil {
			log.Error("Failed to insert user", "error", err, "connectionID", connection.ConnectionID)
			return false
		}
		log.Info("Inserted user", "userID", userID, "connectionID", connection.ConnectionID)

		var pk int64
		pk, err = auth.InsertPublicKey(userID, key)
		if err != nil {
			log.Error("Failed to insert public key", "error", err, "connectionID", connection.ConnectionID)
			return false
		}
		log.Info("Inserted public key", "pk", pk, "connectionID", connection.ConnectionID)

		result, err = auth.CheckPublicKey(ctx, key)

		log.Info("Checked public key", "result", result, "error", err, "connectionID", connection.ConnectionID)
	} else {
		log.Info("Public key already exists", "result", result, "connectionID", connection.ConnectionID)
	}
	if err != nil {
		log.Error("Failed to check public key", "error", err, "connectionID", connection.ConnectionID)
		return false
	}
	connection.SetCharmID(result.ID)
	if ed25519PrivateKey != nil {
		affected, err := auth.UpdatePrivateKey(*privateKeyId, &result.ID, connectionID)
		if err != nil {
			log.Error("Failed to update private key", "error", err, "connectionID", connection.ConnectionID)
			return false
		}
		log.Info("Updated private key", "affected", affected, "connectionID", connection.ConnectionID)
		if affected < 1 {
			log.Error("Failed to update private key, affected 0", "error", err, "connectionID", connection.ConnectionID)
			return false
		}
	}
	if textKeyId != nil {
		affected, err := auth.UpdateTextPublicKey(*textKeyId, &result.ID, connectionID)
		if err != nil {
			log.Error("Failed to update text public key", "error", err, "connectionID", connection.ConnectionID)
			return false
		}
		log.Info("Updated text public key", "affected", affected, "connectionID", connection.ConnectionID)

		if affected < 1 {
			log.Error("Failed to update text public key, affected 0", "error", err, "connectionID", connection.ConnectionID)
			return false
		}
	}
	if hashKeyId != nil {
		affected, err := auth.UpdateHashPublicKey(*hashKeyId, &result.ID, connectionID)
		if err != nil {
			log.Error("Failed to update hash public key", "error", err, "connectionID", connection.ConnectionID)
			return false
		}
		log.Info("Updated hash public key", "affected", affected, "connectionID", connection.ConnectionID)
		if affected < 1 {
			log.Error("Failed to update hash public key, affected 0", "error", err, "connectionID", connection.ConnectionID)
			return false
		}
	}
	ctx.Permissions().Extensions["charm-id"] = result.ID
	connections.Set(*connection.ConnectionID, &connection)
	ctx.SetValue("connection", connection)
	ctx.Permissions().Extensions["charm-name"] = result.Name
	log.Info("Setting permissions extensions", "charm-id", result.ID, "charm-name", result.Name, "connectionID", connection.ConnectionID)
	jsonRoles, err := json.Marshal(result.Roles)
	if err != nil {
		log.Error("Failed to marshal roles", "error", err)
		return false
	}
	log.Info("Setting permissions extensions", "charm-roles", string(jsonRoles))
	ctx.Permissions().Extensions["charm-roles"] = string(jsonRoles)
	ctx.Permissions().Extensions["charm-created-at"] = result.CreatedAt.Format(time.RFC3339)
	ctx.Permissions().Extensions["charm-public-key-created-at"] = result.PublicKeyCreatedAt.Format(time.RFC3339)
	ctx.Permissions().Extensions["charm-public-key-type"] = result.PublicKeyType
	ctx.Permissions().Extensions["charm-public-key"] = result.PublicKeyString

	log.Info("Setting permissions extensions", "charm-created-at", result.CreatedAt.Format(time.RFC3339), "charm-public-key-created-at", result.PublicKeyCreatedAt.Format(time.RFC3339), "charm-public-key-type", result.PublicKeyType, "charm-public-key", result.PublicKeyString)

	return true
}
